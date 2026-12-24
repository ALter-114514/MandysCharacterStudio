--!strict
-- World-space preview worker for the Mandy Love protagonist panel.
-- The DLL only publishes a stable 64-bit model key. Model streaming and ped creation happen here,
-- inside vise.on_tick, through VISE's verified script-native wrappers.

local MenuBridge = require("menu_bridge")
local NpcDirector = require("npc_director")

local MENU_ID = "mandy_live_preview"
local bridge = MenuBridge.new()
local page = bridge:add_menu(
    MENU_ID,
    "Mandy 即时人物预览",
    "由 Mandy Love 的 = 人物面板自动使用；这里不需要手动操作。"
)
page:add_action(
    "status",
    "即时预览已连接",
    "单击 Mandy 面板中的人物卡后，原版 NPC 会直接生成在玩家面前。",
    nil
)

local cast = NpcDirector.Director.new({
    auto_cleanup_on_unload = true,
    default_cleanup_mode = "delete",
    prune_dead_on_tick = true,
})

local synced = false
local last_raw: string? = nil
local last_session: string? = nil
local last_seq = 0
local active_key: string? = nil
local pending_player_switch: {
    model: string,
    ped: string?,
    old_ped: string?,
    elapsed_ms: number,
    announced_wait: boolean,
}? = nil
-- Stable model keys requested by clothing/custom-model actions. A retained reference keeps the
-- model resident while the world is running; if the game or a save transition drops it, the next
-- request re-acquires it instead of trusting a stale in-memory flag. Outfit requests use a short
-- refresh window so individual look files recover after streaming eviction without flooding the
-- single-slot command bridge on every 32 ms retry.
local MODEL_RETRY_INTERVAL_MS = 250.0
local MAX_PENDING_MODEL_ATTEMPTS = 32
local OUTFIT_SUCCESS_REFRESH_INTERVAL_MS = 1000.0
local OUTFIT_FAILED_RETRY_INTERVAL_MS = 500.0
local OUTFIT_MAX_FAILED_ATTEMPTS = 2
local OUTFIT_EXHAUSTED_RETRY_INTERVAL_MS = 10000.0
local retained_models: {
    [string]: { requested_at: number, loaded_seen: boolean, attempts: number },
} = {}
type OutfitRequestState = {
    last_attempt: number,
    failed_attempts: number,
}
local requested_outfits: { [string]: OutfitRequestState } = {}
local input_blocked = false
local clock_ms = 0.0

local function now_ms(): number
    return clock_ms
end

local function forget_outfits(model: string)
    local prefix = model .. ":"
    for key in pairs(requested_outfits) do
        if string.sub(key, 1, #prefix) == prefix then
            requested_outfits[key] = nil
        end
    end
end

local function native_handle_has_signal(ok: boolean, handle: any): boolean
    if not ok or handle == nil then
        return false
    end
    local text = if type(handle) == "string" then handle else tostring(handle)
    -- VISE represents an unset native handle as sixteen NUL bytes. That is a non-empty Lua
    -- string, so the old nil/""/all-zero check treated every failed request as successful.
    local signal = string.gsub(text, "%z", "")
    signal = string.gsub(signal, "%s", "")
    return #signal > 0 and string.match(signal, "^[0xX]+$") == nil
end

local CONTROL_GROUPS = { 0, 1, 2 }
local BLOCKED_INPUT_NAMES = {
    "INPUT_LOOK_LR",
    "INPUT_LOOK_UD",
    "INPUT_LOOK_UP_ONLY",
    "INPUT_LOOK_DOWN_ONLY",
    "INPUT_LOOK_LEFT_ONLY",
    "INPUT_LOOK_RIGHT_ONLY",
    "INPUT_LOOK_BEHIND",
    "INPUT_MOVE_LR",
    "INPUT_MOVE_UD",
    "INPUT_MOVE_UP_ONLY",
    "INPUT_MOVE_DOWN_ONLY",
    "INPUT_MOVE_LEFT_ONLY",
    "INPUT_MOVE_RIGHT_ONLY",
    "INPUT_SPRINT",
    "INPUT_JUMP",
    "INPUT_DUCK",
    "INPUT_ATTACK",
    "INPUT_ATTACK2",
    "INPUT_AIM",
    "INPUT_MELEE_ATTACK_LIGHT",
    "INPUT_MELEE_ATTACK_HEAVY",
    "INPUT_MELEE_ATTACK_ALTERNATE",
    "INPUT_MELEE_BLOCK",
    "INPUT_ACTION",
    "INPUT_CONTEXT",
    "INPUT_CONTEXT_SECONDARY",
    "INPUT_COVER",
    "INPUT_PHONE",
    "INPUT_NEXT_CAMERA",
    "INPUT_SNIPER_ZOOM",
    "INPUT_SNIPER_ZOOM_IN_ONLY",
    "INPUT_SNIPER_ZOOM_OUT_ONLY",
    "INPUT_LOCK_ON",
    "INPUT_DRAW_WEAPON",
    "INPUT_RELOAD",
    "INPUT_SPECIAL_ABILITY",
    "INPUT_NEXT_WEAPON",
    "INPUT_PREV_WEAPON",
    "INPUT_TALK",
    "INPUT_DIVE",
    "INPUT_VEH_ACCELERATE",
    "INPUT_VEH_BRAKE",
    "INPUT_VEH_MOVE_LR",
    "INPUT_VEH_MOVE_UD",
    "INPUT_VEH_EXIT",
    "INPUT_VEH_HORN",
    "INPUT_VEH_HAND_BRAKE",
    "INPUT_VEH_RADIO_WHEEL",
    "INPUT_VEH_ATTACK",
}
local BLOCKED_CONTROLS = {}
for _, name in ipairs(BLOCKED_INPUT_NAMES) do
    -- Game control hashes are computed from the lower-case joaat spelling. Passing the
    -- upper-case display names silently disables a non-existent control hash instead of
    -- blocking camera look, melee, aim or attack.
    BLOCKED_CONTROLS[#BLOCKED_CONTROLS + 1] = vise.joaat(string.lower(name))
end
local warned_native: { [string]: boolean } = {}

local function log(message: string)
    pcall(vise.log, "[mandy-live-preview] " .. message)
end

local function valid_handle(handle: unknown): boolean
    return type(handle) == "string"
        and #(handle :: string) == 16
        and handle ~= string.rep("\0", 16)
end

local function entity_exists(handle: unknown): boolean
    if not valid_handle(handle) then
        return false
    end
    local ok, exists = pcall(
        vise.native.call,
        "ENTITY::DOES_ENTITY_EXIST",
        "h->b",
        handle
    )
    return ok and exists == true
end

local function apply_player_control(_active: boolean)
    -- The panel is a separate foreground Win32 window and its low-level mouse/keyboard guard
    -- already consumes clicks, wheel and gameplay keys. Changing SET_PLAYER_CONTROL or
    -- DISABLE_PLAYER_FIRING here raced the borrowed complete body (`lucia_body=theirs`) and
    -- could terminate VODKA exactly while opening the panel. Keep the input lock to the verified
    -- per-control API below; it blocks movement/camera/actions without mutating player state.
end

local function apply_control_group(group: number, active: boolean)
    for _, control in ipairs(BLOCKED_CONTROLS) do
        local ok, error_message = pcall(
            vise.native.call,
            "PAD::DISABLE_CONTROL_ACTION",
            "i32,u32,b->",
            group,
            control,
            active
        )
        if not ok and not warned_native["DISABLE_CONTROL_ACTION"] then
            warned_native["DISABLE_CONTROL_ACTION"] = true
            log("DISABLE_CONTROL_ACTION failed: " .. tostring(error_message))
        end
    end
end

local function apply_input_block(active: boolean, announce: boolean?)
    input_blocked = active
    apply_player_control(active)
    -- Full-width lock only on the state transition. Per-frame reapplication below uses the
    -- verified player group so the 49 controls no longer cost 147 native calls at 30-60 Hz.
    for _, group in ipairs(CONTROL_GROUPS) do
        apply_control_group(group, active)
    end
    if announce ~= false then
        log(active and "modal panel input locked" or "modal panel input released")
    end
end

local function reapply_input_block()
    apply_player_control(true)
    apply_control_group(0, true)
end

if type(vise.on_unload) == "function" then
    pcall(vise.on_unload, function(reason: string)
        if reason ~= "shutdown" and input_blocked then
            apply_input_block(false)
        end
    end)
end

local function player_pose(): (number?, number?, number?, number?)
    local ok_p, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_p or type(ped) ~= "string" then
        return nil, nil, nil, nil
    end

    local ok_c, x, y, z = pcall(
        vise.native.call,
        "ENTITY::GET_ENTITY_COORDS",
        "h,b->v3",
        ped,
        true
    )
    if not ok_c or type(x) ~= "number" or type(y) ~= "number" or type(z) ~= "number" then
        return nil, nil, nil, nil
    end

    local heading = 0.0
    local ok_h, h = pcall(vise.native.call, "ENTITY::GET_ENTITY_HEADING", "h->f32", ped)
    if ok_h and type(h) == "number" and h == h then
        heading = h
    end
    return x, y, z, heading
end

local function restore_pending_old_ped()
    local pending = pending_player_switch
    if pending ~= nil and pending.old_ped ~= nil and entity_exists(pending.old_ped) then
        pcall(vise.native.call, "ENTITY::SET_ENTITY_VISIBLE", "h,b->", pending.old_ped, true)
    end
end

local function clear_preview(reason: string?)
    if pending_player_switch ~= nil then
        restore_pending_old_ped()
        if pending_player_switch.ped ~= nil then
            cast:delete(pending_player_switch.ped)
        end
        pending_player_switch = nil
    end
    cast:cleanup("delete")
    active_key = nil
    if reason ~= nil then
        log(reason)
    end
end

local function finish_player_switch(): boolean
    local pending = pending_player_switch
    if pending == nil then
        return false
    end
    local ped = pending.ped
    if ped == nil then
        if pending.elapsed_ms >= 9000.0 then
            log("live model switch timed out waiting for ped spawn (" .. pending.model .. ")")
            restore_pending_old_ped()
            pending_player_switch = nil
        end
        return false
    end

    local ok_ready, ready = pcall(
        vise.native.call,
        "PLAYER::_IS_PROTAGONIST_PED_READY_FOR_SWITCH",
        "h->b",
        ped
    )
    if not ok_ready or ready ~= true then
        if pending.elapsed_ms >= 6000.0 then
            log(
                string.format(
                    "live model switch timed out waiting for ped readiness (%s): ok=%s ready=%s",
                    pending.model,
                    tostring(ok_ready),
                    tostring(ready)
                )
            )
            restore_pending_old_ped()
            cast:delete(pending.ped)
            pending_player_switch = nil
        elseif not pending.announced_wait and pending.elapsed_ms >= 500.0 then
            pending.announced_wait = true
            log(
                "live model ped spawned; waiting for game swap readiness for "
                    .. pending.model
            )
        end
        return false
    end

    -- VISE-verified GTA VI 1.0.2.1 safe Path A:
    -- (player 0, target ped, keepTasks=false, false, false) -> bool.
    local ok_swap, swapped = pcall(
        vise.native.call,
        "PLAYER::_CHANGE_PLAYER_TO_PED",
        "i32,h,b,b,b->b",
        0,
        ped,
        false,
        false,
        false
    )
    if not ok_swap or swapped ~= true then
        log(
            string.format(
                "live model swap rejected for %s: ok=%s result=%s",
                pending.model,
                tostring(ok_swap),
                tostring(swapped)
            )
        )
        restore_pending_old_ped()
        cast:delete(pending.ped)
        pending_player_switch = nil
        return false
    end

    -- The spawned ped is now the local player. Never let the preview director delete it.
    cast:untrack(ped)
    -- Path A transfers control to the new ped but leaves the previous player ped in the world.
    -- Delete that detached old ped immediately so model switching never creates a duplicate NPC.
    if pending.old_ped ~= nil and pending.old_ped ~= pending.ped then
        local removed = cast:delete(pending.old_ped)
        log(
            "removed previous player ped after model switch: "
                .. tostring(pending.old_ped)
                .. " deleted="
                .. tostring(removed)
        )
    end
    active_key = pending.model
    pending_player_switch = nil
    log("live complete model swap succeeded: " .. pending.model)
    return true
end

local function swap_player_to_model(model: string)
    clear_preview("starting live complete model swap")
    local x, y, z, heading = player_pose()
    if x == nil or y == nil or z == nil or heading == nil then
        log("live model swap skipped: player position unavailable")
        return
    end
    local ok_old, old_player_ped = pcall(
        vise.native.call,
        "PLAYER::PLAYER_PED_ID",
        "->h"
    )
    local old_ped: string? = if ok_old and valid_handle(old_player_ped)
        then old_player_ped
        else nil

    -- Register ownership before hiding the current player or asking the director to spawn. The
    -- spawn callback is asynchronous; cancellation/model reselection must already know which ped
    -- to restore, and late callbacks must not take ownership from a newer request.
    local pending = {
        model = model,
        ped = nil,
        old_ped = old_ped,
        elapsed_ms = 0.0,
        announced_wait = false,
    }
    pending_player_switch = pending
    if old_ped ~= nil then
        -- Hide the old player before the target ped is spawned so the switch never shows two
        -- characters side by side. A failed/cancelled switch restores visibility.
        pcall(vise.native.call, "ENTITY::SET_ENTITY_VISIBLE", "h,b->", old_ped, false)
    end

    local request_id = cast:spawn_async({
        model = model,
        x = x,
        y = y,
        z = z,
        heading = heading,
        snap_ground = true,
        invincible = true,
        block_non_temp_events = true,
        mission_entity = true,
        visible = true,
        search_radius = 3.0,
        timeout_ms = 8000,
        tag = "mandy-live-player-model",
        behavior = "none",
    }, function(ped: string?, err: string?)
        if pending_player_switch ~= pending then
            -- This request was cancelled or superseded. It may still finish after its owner was
            -- cleared; never let its late result become the player or leak a tracked ped.
            if ped ~= nil then
                cast:delete(ped)
            end
            return
        end
        if ped == nil then
            log("live model ped spawn failed: " .. tostring(err or "unknown error"))
            restore_pending_old_ped()
            pending_player_switch = nil
            return
        end
        pending.ped = ped
        -- Spawning and the game's protagonist-switch readiness are separate asynchronous
        -- phases. Start the readiness timeout only after the new ped exists; otherwise a slow
        -- spawn can consume the entire readiness window before we even ask the game.
        pending.elapsed_ms = 0.0
        log("spawned live model ped " .. model .. " at " .. tostring(ped))
    end)

    if request_id == 0 then
        clear_preview("live model spawn request was not accepted")
    else
        log(string.format("queued live model switch request %d for %s", request_id, model))
    end
end

local function spawn_preview(model: string)
    clear_preview("replacing the previous preview")
    active_key = model

    local x, y, z, heading = player_pose()
    if x == nil or y == nil or z == nil or heading == nil then
        active_key = nil
        log("player position unavailable")
        return
    end

    -- Put the NPC clearly in front of and slightly beside the player, facing back toward them.
    local radians = heading * math.pi / 180.0
    local forward_x = -math.sin(radians)
    local forward_y = math.cos(radians)
    local right_x = math.cos(radians)
    local right_y = math.sin(radians)
    local spawn_x = x + forward_x * 2.25 + right_x * 0.65
    local spawn_y = y + forward_y * 2.25 + right_y * 0.65
    local face_player = (heading + 180.0) % 360.0

    local request_id = cast:spawn_async({
        model = model,
        x = spawn_x,
        y = spawn_y,
        z = z,
        heading = face_player,
        snap_ground = true,
        invincible = true,
        block_non_temp_events = true,
        mission_entity = true,
        visible = true,
        search_radius = 2.5,
        timeout_ms = 8000,
        tag = "mandy-live-preview",
        behavior = "none",
    }, function(ped: string?, err: string?)
        if ped == nil then
            active_key = nil
            log("spawn failed: " .. tostring(err or "unknown error"))
            return
        end

        pcall(vise.native.call, "TASK::TASK_STAND_STILL", "h,i32->", ped, -1)
        pcall(
            vise.native.call,
            "ENTITY::SET_ENTITY_HEADING",
            "h,f32->",
            ped,
            face_player
        )
        log("spawned " .. tostring(active_key) .. " as ped " .. tostring(ped))
    end)

    if request_id == 0 then
        clear_preview("model request was not accepted")
    else
        log(string.format("queued request %d for %s", request_id, model))
    end
end

local function handle_command(raw: string)
    if raw == last_raw then
        return
    end
    last_raw = raw

    local command = MenuBridge.parse_command(raw)
    if command == nil or command.menu_id ~= MENU_ID then
        return
    end
    if command.session == last_session and command.seq <= last_seq then
        return
    end
    last_session = command.session
    last_seq = command.seq

    -- Every command carries the current modal state. This keeps the input lock correct even when a
    -- background model request replaces the dedicated block/unblock command in VISE's single slot.
    local panel_open = string.match(raw, '"panel_open"%s*:%s*(%a+)') == "true"
    if panel_open ~= input_blocked then
        apply_input_block(panel_open)
    end
    if command.item_id == "cancel" then
        clear_preview("preview cancelled by the game panel")
        return
    end
    if command.item_id == "block_input" then
        return
    end
    if command.item_id == "unblock_input" then
        return
    end
    if command.item_id == "switch_model" then
        local model = string.match(raw, '"model"%s*:%s*"(0[xX][0-9A-Fa-f]+)"')
        if model == nil then
            log("switch_model command contained no model key")
            return
        end
        swap_player_to_model(string.upper(model))
        return
    end
    if command.item_id == "load" or command.item_id == "load_outfit" then
        local model = string.match(raw, '"model"%s*:%s*"(0[xX][0-9A-Fa-f]+)"')
        if model ~= nil then
            model = string.upper(model)
            local now = now_ms()
            local look = tonumber(string.match(raw, '"look"%s*:%s*(%d+)') or "")
            local collection = tonumber(string.match(raw, '"collection"%s*:%s*(%d+)') or "")
            local component_pack = collection ~= nil and collection > 0
            local model_loaded = false

            if not component_pack then
                local state = retained_models[model]
                local had_reference = state ~= nil
                local ok_loaded, loaded = pcall(
                    vise.native.call,
                    "STREAMING::HAS_MODEL_LOADED",
                    "u64->b",
                    model
                )
                model_loaded = ok_loaded and loaded == true
                local model_lost = ok_loaded
                    and state ~= nil
                    and state.loaded_seen
                    and loaded ~= true
                if model_lost then
                    retained_models[model] = nil
                    forget_outfits(model)
                    state = nil
                end

                local pending_retry = ok_loaded
                    and not model_loaded
                    and state ~= nil
                    and not state.loaded_seen
                    and (
                        (
                            state.attempts < MAX_PENDING_MODEL_ATTEMPTS
                            and (now - state.requested_at) >= MODEL_RETRY_INTERVAL_MS
                        )
                        or (
                            state.attempts >= MAX_PENDING_MODEL_ATTEMPTS
                            and (now - state.requested_at) >= 5000.0
                        )
                    )
                local need_reference = state == nil or pending_retry
                if need_reference then
                    local exhausted = state ~= nil
                        and state.attempts >= MAX_PENDING_MODEL_ATTEMPTS
                    local attempts: number
                    if model_lost or state == nil or exhausted then
                        attempts = 1
                    else
                        attempts = state.attempts + 1
                    end
                    -- Acquire our own reference even when an NPC already made the model resident;
                    -- otherwise moving away from that NPC can still evict a "cached" model.
                    if had_reference and model_lost then
                        pcall(
                            vise.native.call,
                            "STREAMING::SET_MODEL_AS_NO_LONGER_NEEDED",
                            "u64->",
                            model
                        )
                    end
                    local ok = pcall(
                        vise.native.call,
                        "STREAMING::REQUEST_MODEL",
                        "u64->",
                        model
                    )
                    if ok then
                        retained_models[model] = {
                            requested_at = now,
                            loaded_seen = model_loaded,
                            attempts = attempts,
                        }
                        log(
                            (model_lost and "re-requested lost dynamic model "
                                or "retained dynamic model ") .. model
                        )
                    end
                elseif model_loaded and state ~= nil and not state.loaded_seen then
                    state.loaded_seen = true
                end
            end

            if command.item_id == "load_outfit" then
                local outfit_key = model .. ":" .. tostring(look or -1)
                local state = requested_outfits[outfit_key]
                -- Component-pack sources have no verified VISE direct outfit loader. Their
                -- decoded catalogue layers are already usable, and `ask_files` handles residency.
                -- Publishing the unsupported request every 120 ms only churned the single-slot
                -- command bridge and delayed the next real panel action.
                if component_pack and collection > 0 then
                    if state == nil then
                        requested_outfits[outfit_key] = {
                            last_attempt = now,
                            failed_attempts = OUTFIT_MAX_FAILED_ATTEMPTS,
                        }
                        log(
                            string.format(
                                "component-pack outfit %s look %s uses decoded/file loading (collection=%s)",
                                model,
                                tostring(look),
                                tostring(collection)
                            )
                        )
                    end
                elseif model_loaded then
                    local failed_attempts = if state == nil then 0 else state.failed_attempts
                    local retry_interval = if failed_attempts == 0
                        then OUTFIT_SUCCESS_REFRESH_INTERVAL_MS
                        elseif failed_attempts >= OUTFIT_MAX_FAILED_ATTEMPTS
                        then OUTFIT_EXHAUSTED_RETRY_INTERVAL_MS
                        else OUTFIT_FAILED_RETRY_INTERVAL_MS
                    local outfit_due = state == nil
                        or (now - state.last_attempt) >= retry_interval
                    if outfit_due then
                        local ok, handle = pcall(
                            vise.native.call,
                            "VISE::_REQUEST_MODEL_OUTFIT",
                            "u64,u32->h",
                            model,
                            look or 0
                        )
                        local handle_valid = native_handle_has_signal(ok, handle)
                        failed_attempts = if handle_valid then 0 else failed_attempts + 1
                        requested_outfits[outfit_key] = {
                            last_attempt = now,
                            failed_attempts = failed_attempts,
                        }
                        if handle_valid or failed_attempts <= OUTFIT_MAX_FAILED_ATTEMPTS then
                            log(
                                string.format(
                                    "request model outfit %s look %s: ok=%s handle_valid=%s failed_attempts=%s",
                                    model,
                                    tostring(look),
                                    tostring(ok),
                                    tostring(handle_valid),
                                    tostring(failed_attempts)
                                )
                            )
                        end
                    end
                end
            end
        end
        return
    end
    if command.item_id == "release" then
        local model = string.match(raw, '"model"%s*:%s*"(0[xX][0-9A-Fa-f]+)"')
        if model ~= nil then
            model = string.upper(model)
            retained_models[model] = nil
            forget_outfits(model)
            local ok = pcall(
                vise.native.call,
                "STREAMING::SET_MODEL_AS_NO_LONGER_NEEDED",
                "u64->",
                model
            )
            log((ok and "released custom model " or "custom model release failed ") .. model)
        end
        return
    end
    if command.item_id == "reset_cache" then
        clear_preview("first frame released cached preview models")
        for model in pairs(retained_models) do
            pcall(
                vise.native.call,
                "STREAMING::SET_MODEL_AS_NO_LONGER_NEEDED",
                "u64->",
                model
            )
        end
        retained_models = {}
        requested_outfits = {}
        log("first frame released every retained model and outfit cache")
        return
    end
    if command.item_id ~= "preview" then
        return
    end

    local model = string.match(raw, '"model"%s*:%s*"(0[xX][0-9A-Fa-f]+)"')
    if model == nil then
        log("preview command contained no model key")
        return
    end
    spawn_preview(string.upper(model))
end

vise.on_tick(function(dt: number)
    clock_ms += dt * 1000.0
    if not synced then
        synced = bridge:sync(true)
    end
    if type(vise.menu) == "table" and type(vise.menu.poll_cmd) == "function" then
        local ok, raw = pcall(vise.menu.poll_cmd)
        if ok and type(raw) == "string" and #raw > 0 then
            handle_command(raw)
        end
    end
    if input_blocked then
        -- SET_PLAYER_CONTROL suppresses movement/camera. Re-apply every frame as well so scripted
        -- systems cannot silently restore controls while the modal panel is still open.
        reapply_input_block()
    end
    if pending_player_switch ~= nil then
        pending_player_switch.elapsed_ms += dt * 1000.0
        finish_player_switch()
    end
    cast:tick(dt)
end)
