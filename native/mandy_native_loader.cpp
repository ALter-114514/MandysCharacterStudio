// Native GTA VI 1.0.2.1 loader and cache for Mandy's Character Studio.
//
// The game's streaming ownership is expressed as a model request paired with an outfit id.
// Keeping only the ped model is not enough for wardrobe files, and discarding a composed look
// on the first refused dress request causes the presets to fail while their source is loading.
// This module owns both lifetimes:
//   * retained model+outfit handles for source wardrobes and anatomy owners;
//   * one persistent apply job that retries the exact composed look until the game accepts it.

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <array>
#include <windows.h>

namespace {

using u8 = std::uint8_t;
using u16 = std::uint16_t;
using u32 = std::uint32_t;
using u64 = std::uint64_t;
using usize = std::uintptr_t;

constexpr usize kArchetypeFromHashRva = 0x000BF810;
constexpr usize kModelRequestRva = 0x007A0F90;
constexpr usize kModelRequestReleaseRva = 0x052D56F0;
constexpr usize kPedOutfitListRva = 0x00FB4C70;
constexpr usize kPedOutfitIdRva = 0x0075E940;
constexpr usize kPedOutfitLoadedRva = 0x0032AC60;
constexpr u16 kModelRequestIndexMask = 0x3FFF;
constexpr u32 kInvalidModelId = 0x003FFFFF;
constexpr int kMaxHolds = 512;
constexpr int kMaxOutfits = 64;
constexpr u32 kRetryIntervalMs = 16;
constexpr u32 kRetryTimeoutMs = 15000;
constexpr u32 kRetryMaxAttempts = kRetryTimeoutMs / kRetryIntervalMs;
constexpr u64 kHoldRefreshAfterMs = 4000;

const u8 kArchetypeCode[] = {
    0x56, 0x57, 0x55, 0x53, 0x48, 0x85, 0xC9, 0x74,
    0x4B, 0x44, 0x8B, 0x15, 0xB4, 0x64, 0x61, 0x07,
};
const u8 kModelRequestCode[] = {
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54,
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38,
    0x40, 0x8A, 0xAC, 0x24, 0xB0, 0x00, 0x00, 0x00,
};
const u8 kModelReleaseCode[] = {
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB7, 0x01,
    0xA9, 0xFF, 0x3F, 0x00, 0x00, 0x75, 0x06, 0x48,
};
const u8 kOutfitListCode[] = {
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48,
    0x8B, 0x3D, 0xC2, 0x49, 0x8F, 0x06, 0x48, 0x85,
    0xFF, 0x0F, 0x94, 0xC0,
};
const u8 kOutfitIdCode[] = {
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0xB8, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xFF, 0x44,
    0x89, 0x01, 0x48, 0x89, 0xCE, 0x48, 0x89, 0x41,
};
const u8 kOutfitLoadedCode[] = {
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC,
    0x38, 0x89, 0xC8, 0xF7, 0xD0, 0xA9, 0xFF, 0xFF,
    0x3F, 0x00, 0x74, 0x3D, 0x44, 0x89, 0xC6, 0x48,
};

struct alignas(16) OutfitId {
    u32 words[4];
};

struct alignas(16) Zero16 {
    u8 bytes[16];
};

struct OutfitPair {
    u32 hash;
    bool preferred;
};

struct HeldOutfit {
    u64 model_key;
    u32 model_id;
    OutfitId outfit;
    u16 word;
    u64 requested_ms;
};

struct RetryJob {
    bool active;
    u32 kind;
    u32 attempts;
    usize source_look;
    u64 ped;
    u64 model_generation;
    u64 outfit_generation;
    u64 started_ms;
    u64 due_ms;
    alignas(16) u8 look[16];
};

using LogFn = void (*)(const char*);
using ArchetypeFromHashFn = usize (*)(u64, u32*, u8);
using ModelOutfitListFn = usize (*)(u64);
using ModelOutfitIdFn = void (*)(OutfitId*, u32, u32);
using ModelRequestWearingFn =
    void (*)(u16*, const u32*, const OutfitId*, const u32*, u8, u8, u8, const Zero16*);
using ModelOutfitLoadedFn = u8 (*)(u32, const OutfitId*, u32);
using ModelRequestReleaseFn = void (*)(u16*);
using OutfitRecordFn = u64 (*)(const u8*);
using DressFn =
    u8 (*)(u64, const u8*, u8, u64, const u8*, const u8*);

usize g_base = 0;
DressFn g_dress = nullptr;
OutfitRecordFn g_outfit_record = nullptr;
LogFn g_log = nullptr;
HeldOutfit g_holds[kMaxHolds] = {};
int g_hold_count = 0;
RetryJob g_job = {};

template <typename T>
bool safe_read(usize address, T* value) {
    if (!value || address < 0x10000) {
        return false;
    }
    SIZE_T transferred = 0;
    return ReadProcessMemory(
               GetCurrentProcess(),
               reinterpret_cast<const void*>(address),
               value,
               sizeof(T),
               &transferred) != 0 &&
           transferred == sizeof(T);
}

void log_line(const char* fmt, ...) {
    if (!g_log) {
        return;
    }
    char buffer[384] = {};
    va_list args;
    va_start(args, fmt);
    std::vsnprintf(buffer, sizeof(buffer), fmt, args);
    va_end(args);
    buffer[sizeof(buffer) - 1] = '\0';
    g_log(buffer);
}

bool code_matches(usize rva, const u8* expected, std::size_t length) {
    if (!g_base || length > 64) {
        return false;
    }
    std::array<u8, 64> actual = {};
    SIZE_T transferred = 0;
    if (!ReadProcessMemory(
            GetCurrentProcess(),
            reinterpret_cast<const void*>(g_base + rva),
            actual.data(),
            length,
            &transferred) ||
        transferred != length) {
        return false;
    }
    return std::memcmp(actual.data(), expected, length) == 0;
}

bool model_outfit_api_ready() {
    return g_base != 0 &&
           code_matches(kArchetypeFromHashRva, kArchetypeCode, sizeof(kArchetypeCode)) &&
           code_matches(kModelRequestRva, kModelRequestCode, sizeof(kModelRequestCode)) &&
           code_matches(kModelRequestReleaseRva, kModelReleaseCode, sizeof(kModelReleaseCode)) &&
           code_matches(kPedOutfitListRva, kOutfitListCode, sizeof(kOutfitListCode)) &&
           code_matches(kPedOutfitIdRva, kOutfitIdCode, sizeof(kOutfitIdCode)) &&
           code_matches(kPedOutfitLoadedRva, kOutfitLoadedCode, sizeof(kOutfitLoadedCode));
}

bool has_apply_api() {
    return g_dress != nullptr && g_outfit_record != nullptr;
}

bool model_id_for_key(u64 key, u32* model_id) {
    if (!model_outfit_api_ready()) {
        return false;
    }
    const auto fn = reinterpret_cast<ArchetypeFromHashFn>(g_base + kArchetypeFromHashRva);
    u32 id = kInvalidModelId;
    const usize archetype = fn(key, &id, 0);
    if (!archetype || id == kInvalidModelId || (id & kInvalidModelId) == kInvalidModelId) {
        return false;
    }
    *model_id = id;
    return true;
}

int read_model_outfits(u64 key, OutfitPair* output, int capacity) {
    if (!model_outfit_api_ready()) {
        return 0;
    }
    const auto fn = reinterpret_cast<ModelOutfitListFn>(g_base + kPedOutfitListRva);
    const usize list = fn(key);
    if (list < 0x10000) {
        return 0;
    }
    u32 count = 0;
    usize data = 0;
    if (!safe_read(list + 4, &count) || !safe_read(list + 8, &data)) {
        return 0;
    }
    if (count == 0 || count > 1024 || data < 0x10000) {
        return 0;
    }
    int written = 0;
    for (u32 index = 0; index < count && written < capacity; ++index) {
        const usize offset = static_cast<usize>(index) * 0x20;
        if (data > static_cast<usize>(-1) - offset - 0x18) {
            return 0;
        }
        const usize entry = data + offset;
        u32 hash = 0;
        u8 pick = 0;
        if (!safe_read(entry, &hash) || !safe_read(entry + 0x18, &pick)) {
            return 0;
        }
        if (!hash) {
            continue;
        }
        output[written++] = OutfitPair{hash, pick != 0};
    }
    return written;
}

bool outfit_id_from_hash(u32 model_id, u32 outfit_hash, OutfitId* outfit) {
    if (!model_outfit_api_ready()) {
        return false;
    }
    const auto fn = reinterpret_cast<ModelOutfitIdFn>(g_base + kPedOutfitIdRva);
    OutfitId id = {};
    fn(&id, model_id, outfit_hash);
    if (!id.words[0]) {
        return false;
    }
    *outfit = id;
    return true;
}

u16 request_model_wearing(u32 model_id, OutfitId outfit) {
    if (!model_outfit_api_ready()) {
        return 0;
    }
    const auto fn = reinterpret_cast<ModelRequestWearingFn>(g_base + kModelRequestRva);
    OutfitId copy = outfit;
    copy.words[3] = 0;
    const u32 zero = 0;
    const Zero16 extra = {};
    u16 word = 0;
    fn(&word, &model_id, &copy, &zero, 6, 1, 1, &extra);
    return (word & kModelRequestIndexMask) != 0 ? word : 0;
}

bool outfit_is_loaded(u32 model_id, OutfitId outfit) {
    if (!model_outfit_api_ready()) {
        return false;
    }
    const auto fn = reinterpret_cast<ModelOutfitLoadedFn>(g_base + kPedOutfitLoadedRva);
    OutfitId copy = outfit;
    copy.words[3] = 0;
    return fn(model_id, &copy, 0) != 0;
}

void release_model_word(u16 word) {
    if (!word || !model_outfit_api_ready()) {
        return;
    }
    const auto fn = reinterpret_cast<ModelRequestReleaseFn>(g_base + kModelRequestReleaseRva);
    fn(&word);
}

bool same_outfit(const OutfitId& left, const OutfitId& right) {
    return left.words[0] == right.words[0] &&
           left.words[1] == right.words[1] &&
           left.words[2] == right.words[2];
}

bool outfit_matches_look(const OutfitId& outfit, const u8* look) {
    u8 bytes[12] = {};
    for (int index = 0; index < 3; ++index) {
        const u32 word = outfit.words[index];
        bytes[index * 4 + 0] = static_cast<u8>(word);
        bytes[index * 4 + 1] = static_cast<u8>(word >> 8);
        bytes[index * 4 + 2] = static_cast<u8>(word >> 16);
        bytes[index * 4 + 3] = static_cast<u8>(word >> 24);
    }
    return std::memcmp(bytes, look, sizeof(bytes)) == 0;
}

bool retain_outfit(u64 key, u32 model_id, OutfitId outfit) {
    const u64 now = GetTickCount64();
    for (int index = 0; index < g_hold_count; ++index) {
        auto& held = g_holds[index];
        if (held.model_key != key || !same_outfit(held.outfit, outfit)) {
            continue;
        }
        if (outfit_is_loaded(held.model_id, held.outfit)) {
            return true;
        }
        if (now - held.requested_ms < kHoldRefreshAfterMs) {
            return true;
        }
        // A story/session rebuild can recycle the game's streaming request manager while this
        // DLL is still loaded. The old handle then stays in our table but no longer retains its
        // outfit. Re-request the exact model+outfit instead of treating table membership as proof
        // of residency; keep the array slot stable so callers still see one hold per resource.
        const u16 refreshed = request_model_wearing(model_id, outfit);
        if (!refreshed) {
            return false;
        }
        held.word = refreshed;
        held.requested_ms = now;
        return true;
    }
    if (g_hold_count >= kMaxHolds) {
        return false;
    }
    const u16 word = request_model_wearing(model_id, outfit);
    if (!word) {
        return false;
    }
    g_holds[g_hold_count++] = HeldOutfit{key, model_id, outfit, word, now};
    return true;
}

void count_key(u64 key, u32* held, u32* loaded) {
    u32 h = 0;
    u32 l = 0;
    for (int index = 0; index < g_hold_count; ++index) {
        if (g_holds[index].model_key != key) {
            continue;
        }
        ++h;
        if (outfit_is_loaded(g_holds[index].model_id, g_holds[index].outfit)) {
            ++l;
        }
    }
    *held = h;
    *loaded = l;
}

int retain_selected(u64 key, const u8* exact_look, bool all_outfits) {
    if (!model_outfit_api_ready()) {
        return -1;
    }
    u32 model_id = 0;
    if (!model_id_for_key(key, &model_id)) {
        return -2;
    }
    OutfitPair pairs[kMaxOutfits] = {};
    const int count = read_model_outfits(key, pairs, kMaxOutfits);
    if (count <= 0) {
        return -3;
    }

    if (all_outfits) {
        bool any = false;
        for (int index = 0; index < count; ++index) {
            OutfitId outfit = {};
            if (outfit_id_from_hash(model_id, pairs[index].hash, &outfit) &&
                retain_outfit(key, model_id, outfit)) {
                any = true;
            }
        }
        return any ? 0 : -4;
    }

    if (exact_look) {
        for (int index = 0; index < count; ++index) {
            OutfitId outfit = {};
            if (outfit_id_from_hash(model_id, pairs[index].hash, &outfit) &&
                outfit_matches_look(outfit, exact_look)) {
                return retain_outfit(key, model_id, outfit) ? 0 : -4;
            }
        }
    }

    int preferred = -1;
    for (int index = 0; index < count; ++index) {
        if (pairs[index].preferred) {
            preferred = index;
            break;
        }
    }
    if (preferred < 0) {
        preferred = 0;
    }
    OutfitId outfit = {};
    if (!outfit_id_from_hash(model_id, pairs[preferred].hash, &outfit)) {
        return -3;
    }
    return retain_outfit(key, model_id, outfit) ? 0 : -4;
}

}  // namespace

struct MlHoldResult {
    std::int32_t code;
    std::uint32_t requested_new;
    std::uint32_t held_for_model;
    std::uint32_t loaded_for_model;
    std::uint32_t outfits_seen;
};

extern "C" {

__declspec(dllexport) void ml_native_set_log(void (*callback)(const char*)) {
    g_log = callback;
}

__declspec(dllexport) void ml_native_configure(
    std::uintptr_t base,
    std::uintptr_t dress_address,
    std::uintptr_t outfit_record_address) {
    g_base = base;
    g_dress = reinterpret_cast<DressFn>(dress_address);
    g_outfit_record = reinterpret_cast<OutfitRecordFn>(outfit_record_address);
    log_line(
        "[native-loader] configured base=%p dress=%p record=%p outfit_api=%d apply_api=%d",
        reinterpret_cast<void*>(g_base),
        reinterpret_cast<void*>(g_dress),
        reinterpret_cast<void*>(g_outfit_record),
        model_outfit_api_ready() ? 1 : 0,
        has_apply_api() ? 1 : 0);
}

__declspec(dllexport) void ml_native_shutdown() {
    int released = 0;
    for (int index = 0; index < g_hold_count; ++index) {
        if (g_holds[index].word) {
            release_model_word(g_holds[index].word);
            ++released;
        }
    }
    g_hold_count = 0;
    g_job.active = false;
    if (released) {
        log_line("[native-loader] released %d retained model+outfit handle(s)", released);
    }
}

__declspec(dllexport) int ml_native_configured() {
    return g_base != 0 && has_apply_api() && model_outfit_api_ready();
}

__declspec(dllexport) MlHoldResult ml_native_hold_all_outfits(std::uint64_t model_key) {
    const u32 before = [&]() {
        u32 held = 0;
        u32 loaded = 0;
        count_key(model_key, &held, &loaded);
        return held;
    }();
    MlHoldResult result = {};
    result.code = retain_selected(model_key, nullptr, true);
    count_key(model_key, &result.held_for_model, &result.loaded_for_model);
    result.requested_new = result.held_for_model > before ? result.held_for_model - before : 0;
    if (result.code != 0 || result.requested_new != 0) {
        log_line(
            "[native-loader] hold-all %016llx code=%d held=%u loaded=%u",
            static_cast<unsigned long long>(model_key),
            result.code,
            result.held_for_model,
            result.loaded_for_model);
    }
    return result;
}

__declspec(dllexport) MlHoldResult ml_native_hold_look(
    std::uint64_t model_key,
    const std::uint8_t* look16) {
    const u32 before = [&]() {
        u32 held = 0;
        u32 loaded = 0;
        count_key(model_key, &held, &loaded);
        return held;
    }();
    MlHoldResult result = {};
    result.code = retain_selected(model_key, look16, false);
    count_key(model_key, &result.held_for_model, &result.loaded_for_model);
    result.requested_new = result.held_for_model > before ? result.held_for_model - before : 0;
    if (result.code != 0 || result.requested_new != 0) {
        log_line(
            "[native-loader] hold-look %016llx code=%d held=%u loaded=%u",
            static_cast<unsigned long long>(model_key),
            result.code,
            result.held_for_model,
            result.loaded_for_model);
    }
    return result;
}

__declspec(dllexport) MlHoldResult ml_native_hold_preferred(std::uint64_t model_key) {
    const u32 before = [&]() {
        u32 held = 0;
        u32 loaded = 0;
        count_key(model_key, &held, &loaded);
        return held;
    }();
    MlHoldResult result = {};
    result.code = retain_selected(model_key, nullptr, false);
    count_key(model_key, &result.held_for_model, &result.loaded_for_model);
    result.requested_new = result.held_for_model > before ? result.held_for_model - before : 0;
    if (result.code != 0 || result.requested_new != 0) {
        log_line(
            "[native-loader] hold-preferred %016llx code=%d held=%u loaded=%u",
            static_cast<unsigned long long>(model_key),
            result.code,
            result.held_for_model,
            result.loaded_for_model);
    }
    return result;
}

__declspec(dllexport) int ml_native_look_loaded(
    std::uint64_t model_key,
    const std::uint8_t* look16) {
    if (!look16 || !model_outfit_api_ready()) {
        return -1;
    }
    u32 model_id = 0;
    if (!model_id_for_key(model_key, &model_id)) {
        return -1;
    }
    OutfitPair pairs[kMaxOutfits] = {};
    const int count = read_model_outfits(model_key, pairs, kMaxOutfits);
    if (count <= 0) {
        return -1;
    }
    for (int index = 0; index < count; ++index) {
        OutfitId outfit = {};
        if (outfit_id_from_hash(model_id, pairs[index].hash, &outfit) &&
            outfit_matches_look(outfit, look16)) {
            return outfit_is_loaded(model_id, outfit) ? 1 : 0;
        }
    }
    return -1;
}

__declspec(dllexport) void ml_native_model_counts(
    std::uint64_t model_key,
    std::uint32_t* held,
    std::uint32_t* loaded) {
    if (!held || !loaded) {
        return;
    }
    count_key(model_key, held, loaded);
}

__declspec(dllexport) int ml_native_retry_submit(
    const std::uint8_t* look16,
    std::uintptr_t source_look,
    std::uint64_t ped,
    std::uint32_t kind,
    std::uint64_t model_generation,
    std::uint64_t outfit_generation) {
    if (!look16 || !has_apply_api()) {
        return 0;
    }
    const u64 now = GetTickCount64();
    std::memset(&g_job, 0, sizeof(g_job));
    std::memcpy(g_job.look, look16, sizeof(g_job.look));
    g_job.active = true;
    g_job.kind = kind;
    g_job.source_look = source_look;
    g_job.ped = ped;
    g_job.model_generation = model_generation;
    g_job.outfit_generation = outfit_generation;
    g_job.started_ms = now;
    g_job.due_ms = now;
    log_line(
        "[native-loader] queued persistent apply kind=%u look=%02x%02x%02x%02x:%02x%02x%02x%02x",
        kind,
        g_job.look[3], g_job.look[2], g_job.look[1], g_job.look[0],
        g_job.look[7], g_job.look[6], g_job.look[5], g_job.look[4]);
    return 1;
}

__declspec(dllexport) void ml_native_retry_cancel(
    std::uint64_t model_generation,
    std::uint64_t outfit_generation,
    int cancel_all) {
    if (!g_job.active) {
        return;
    }
    if (cancel_all ||
        (g_job.model_generation == model_generation &&
         g_job.outfit_generation == outfit_generation)) {
        const u32 cancelled_kind = g_job.kind;
        g_job.active = false;
        log_line(
            "[native-loader] cancelled persistent apply kind=%u before acceptance",
            cancelled_kind);
    }
}

__declspec(dllexport) int ml_native_retry_poll(
    std::uint64_t model_generation,
    std::uint64_t outfit_generation,
    std::uintptr_t expected_ped,
    std::uintptr_t* accepted_look,
    std::uint64_t* accepted_model_generation,
    std::uint64_t* accepted_outfit_generation,
    std::uint32_t* attempts_out) {
    if (!g_job.active) {
        return 0;
    }
    if (!expected_ped || expected_ped != g_job.ped) {
        log_line("[native-loader] cancelled retry because the local player owner changed");
        g_job.active = false;
        return 4;
    }
    if (g_job.model_generation != model_generation ||
        g_job.outfit_generation != outfit_generation) {
        log_line("[native-loader] cancelled stale retry generation");
        g_job.active = false;
        return 4;
    }
    const u64 now = GetTickCount64();
    if (now - g_job.started_ms >= kRetryTimeoutMs ||
        g_job.attempts >= kRetryMaxAttempts) {
        if (attempts_out) {
            *attempts_out = g_job.attempts;
        }
        log_line(
            "[native-loader] apply timed out after %u attempts",
            g_job.attempts);
        g_job.active = false;
        return 3;
    }
    if (now < g_job.due_ms) {
        if (attempts_out) {
            *attempts_out = g_job.attempts;
        }
        return 1;
    }
    g_job.due_ms = now + kRetryIntervalMs;
    ++g_job.attempts;
    const u64 token = g_outfit_record(g_job.look);
    if (!token) {
        if (attempts_out) {
            *attempts_out = g_job.attempts;
        }
        return 1;
    }
    alignas(16) u8 blocks[64] = {};
    const u8 accepted = g_dress(
        g_job.ped,
        g_job.look,
        2,
        token,
        blocks,
        blocks + 32);
    if (attempts_out) {
        *attempts_out = g_job.attempts;
    }
    if (!accepted) {
        return 1;
    }
    if (accepted_look) {
        *accepted_look = g_job.source_look;
    }
    if (accepted_model_generation) {
        *accepted_model_generation = g_job.model_generation;
    }
    if (accepted_outfit_generation) {
        *accepted_outfit_generation = g_job.outfit_generation;
    }
    log_line(
        "[native-loader] game accepted persistent apply kind=%u after %u attempt(s)",
        g_job.kind,
        g_job.attempts);
    g_job.active = false;
    return 2;
}

__declspec(dllexport) int ml_native_retry_pending() {
    return g_job.active ? 1 : 0;
}

__declspec(dllexport) std::uintptr_t ml_native_retry_source_look() {
    return g_job.active ? g_job.source_look : 0;
}

__declspec(dllexport) std::uint32_t ml_native_retry_kind() {
    return g_job.kind;
}

__declspec(dllexport) int ml_native_retry_cancel_source(std::uintptr_t source_look) {
    if (!g_job.active || !source_look || g_job.source_look != source_look) {
        return 0;
    }
    g_job.active = false;
    log_line("[native-loader] cancelled retry whose source look was released");
    return 1;
}

}  // extern "C"
