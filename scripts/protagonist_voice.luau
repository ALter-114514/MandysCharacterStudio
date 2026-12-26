-- Protagonist voice-context guard (VISE Luau companion for protagonist-swap.dll)
-- Passive observer only: never clears action-point dialogue state and never
-- replaces the game-owned playable voice.
--
-- Darner/VODKA integration note: in complete-body mode the live ped model is
-- Mandy/Vicki/etc, while the playable identity can remain Lucia or Jason.
-- The playable identity must win over the model lookup, otherwise the game
-- treats the protagonist as the borrowed model and drops event voice,
-- subtitles and lip-sync tracks.

local PERSCHAR_JASON = 0x072B3FF4
local PERSCHAR_LUCIA = 0xD058819F

-- Never override the two playable identities. The game already builds their full voice,
-- subtitle and lip-sync tracks from RECORD_IDENTITY (Lucia 0xD058819F / Jason 0x072B3FF4).
-- The old "cal"/"abel" fallback names belong to unrelated story NPCs and replaced the
-- protagonist voice with a track that event scripts could not lip-sync or subtitle.
local INI_VOICE: { [number]: string } = {}

-- Map of model key (low 32 bits) -> GTA VI voice name for all 312 roster characters
local MODEL_VOICES: { [number]: string } = {
    [0xD94F2D9D] = "abe_gonzales", -- Abe
    [0xFA3DB54C] = "abel", -- Abel
    [0x7F82B78F] = "alex", -- Alex
    [0x7574E857] = "ali", -- Ali
    [0xB3DB3B07] = "alicia", -- Alicia
    [0x0D88BA9F] = "alvan_west", -- Alvan West
    [0x82974E05] = "anchor_bartender", -- Anchor Bartender
    [0x75311613] = "hotel_playboy", -- Andre
    [0xE2870F62] = "andrea", -- Andrea
    [0x6C6F56A8] = "andres_deleon", -- Andrés
    [0x7FCE35BA] = "hollow_earther", -- Andrew
    [0xACCFEA5B] = "andrew_node", -- Andrew Node
    [0xFCEBB54F] = "andy", -- Andy
    [0xFBAA8DE1] = "annabelle", -- Annabelle
    [0xCEC5D72F] = "arnold_rubio", -- Arnold Rubio
    [0x76E56192] = "artim", -- Artim
    [0x8907CE36] = "aussie", -- Aussie
    [0x6155D398] = "baeluxe", -- Bae-Luxe
    [0x3009DDB6] = "bailey", -- Bailey
    [0x7CD6714B] = "bailey_moore", -- Bailey Moore
    [0x274214C5] = "bar_aviator1", -- Bar Aviator1
    [0xBC284E40] = "bar_aviator2", -- Bar Aviator2
    [0xC10F3125] = "bar_aviator4", -- Bar Aviator4
    [0x2BC9A4F6] = "bar_dancer", -- Bar Dancer
    [0x00B8E852] = "beau_carson", -- Beau
    [0xF5E5884C] = "beefslap", -- Beefslap
    [0xC5500518] = "beelzebub", -- Beelzebub
    [0x97334865] = "benicio_banda", -- Benicio
    [0xAAC1D224] = "bert", -- Bert
    [0xD913FF5F] = "bianca_celestino", -- Bianca
    [0x559AAB0E] = "big_mike", -- Big Mike
    [0x19D3CF93] = "billy", -- Billy
    [0x740FAA34] = "bj", -- BJ
    [0xB3922BDB] = "bledar", -- Bledar
    [0x95CFDB51] = "bones", -- Bones
    [0x2E80440A] = "boobie_driver", -- Boobie Driver
    [0x2A7E7C3F] = "boobie_ike", -- Boobie Ike
    [0x920173BC] = "bret_vogel", -- Bret Vogel
    [0x5629A1D7] = "brian_bradley", -- Brian Bradley
    [0xED6C91A8] = "brian_heder", -- Brian Heder
    [0x82D9B48C] = "briana", -- Briana
    [0x77360262] = "buck_wilder", -- Buck Wilder
    [0x42B22AEA] = "bud", -- Bud
    [0xED9568B5] = "buddy_krever", -- Buddy Krever
    [0x42AF58B2] = "burim", -- Burim
    [0x07999C07] = "bush", -- Bush
    [0x46360CD8] = "cal", -- Cal
    [0x38B41760] = "cal_brother_in_law", -- Cal Brother In Law
    [0xA336CDDA] = "cal_sister", -- Cal Sister
    [0xD0FE7391] = "cameron", -- Cameron
    [0xA6AC6C9E] = "camila_fuentes", -- Camila Fuentes
    [0x71254022] = "carter_abbott", -- Carter
    [0xFBC242A2] = "cass", -- Cass
    [0x83946854] = "castro", -- Castro
    [0xB96821F6] = "catfish", -- Catfish
    [0x52DC13EB] = "cecilia_richardson", -- Cecilia
    [0xEBEAE732] = "hotel_widow", -- Celine
    [0xB8965F5A] = "cellerica_cassie", -- Cellerica Cassie
    [0x70D1575E] = "cellerica_jenna", -- Cellerica Jenna
    [0x33E23B98] = "cellerica_lauren", -- Cellerica Lauren
    [0xE03C2D7F] = "cellerica_megan", -- Cellerica Megan
    [0xFB60CC6E] = "cellerica_natalie", -- Cellerica Natalie
    [0x31A025B2] = "cerise", -- Cerise
    [0xE02803C6] = "cesar_navarro", -- César
    [0x1BEE4F7B] = "chester", -- Chester
    [0x4D3C357B] = "chester_fuller", -- Chester #2
    [0xE49A3B8D] = "chuck", -- Chuck
    [0x11B410C1] = "club_vip_guest", -- Club VIP Guest
    [0x03E6177A] = "construction_boss", -- Construction Boss
    [0x96DED18D] = "cordite_brown", -- Cordite Brown
    [0x2906A50C] = "courtney", -- Courtney
    [0x9DE1FF1F] = "courtney_maypole", -- Courtney Maypole
    [0xA9C2772E] = "cryptonut", -- Cryptonut
    [0xEA3491B8] = "cullen", -- Cullen
    [0xEAF56172] = "danny", -- Danny
    [0xDDD8FA46] = "dante_fresh", -- Dante Fresh
    [0xB70A3672] = "dardan", -- Dardan
    [0xA15DECEA] = "darianna", -- Darianna
    [0x6A9C8CB1] = "dave", -- Dave
    [0xBB7F364E] = "dealergoon_joe", -- Dealergoon Joe
    [0x70037EDB] = "dealergoon_milton", -- Dealergoon Milton
    [0x0672B1B0] = "debora", -- Debora
    [0x4FFBAD08] = "delights_bartender", -- Delights Bartender
    [0x2D39D637] = "delights_bouncer", -- Delights Bouncer
    [0x21686FA7] = "delights_dj", -- Delights Club DJ
    [0xD981E7D1] = "dick_pic", -- Dick Pic
    [0xAE43BE37] = "dirtycop_01", -- Dirtycop #1
    [0xCACF75AD] = "dirtycop_02", -- Dirtycop #2
    [0x83914DDC] = "dj_pretzel", -- DJ Pretzel
    [0xC4F0EB23] = "dj_sj_manager", -- DJ Sj Manager
    [0x0F85861B] = "dj_tipdollaz", -- DJ TipDollaz
    [0xCDCF18F0] = "chart_bestman", -- Dobbs
    [0x04A78598] = "dodo_steve", -- Dodo Steve
    [0x40B6CA08] = "donatello_assistant", -- Donatello Assistant
    [0x8122A316] = "donatello_lambrini", -- Donatello Lambrini
    [0x93458094] = "donnie", -- Donnie
    [0x30BA6E27] = "dook", -- Dook
    [0xA07D09DF] = "dorean", -- Dorean
    [0xDADB208D] = "douche", -- Douche
    [0x57DE53D4] = "doug", -- Doug
    [0x288453DE] = "dr_merle", -- Dr Merle
    [0x02AE605D] = "dr_ray_dangelo", -- Dr Ray Dangelo
    [0xDD1586B4] = "dr_bill", -- Dr. Bill
    [0x2858499B] = "drequan", -- Dre'Quan
    [0x38F8C03E] = "dumpster", -- Dumpster
    [0x1724F0BC] = "dunk", -- Dunk
    [0xECA72031] = "dwnply", -- DWNPLY
    [0x6853E280] = "dylan_mac", -- Dylan Mac
    [0xB60A28D1] = "ej_billysgang", -- Ej Billysgang
    [0x8E0EE0A4] = "elonzo", -- Elonzo
    [0x9274D7CB] = "emelda", -- Emelda
    [0xD901B9C0] = "emilio_rayos", -- Emilio
    [0x5EFA6C5B] = "enrique_romero", -- Enrique Romero
    [0xB4CD7370] = "erin_henshaw", -- Erin Henshaw
    [0xF32CAC46] = "erjon", -- Erjon
    [0xCBFB22DE] = "ernesto", -- Ernesto
    [0x0C32C876] = "evelyn_andrews", -- Evelyn
    [0x5E8ADD98] = "fabi", -- Fabi
    [0x74B6EC24] = "fabien_larouche", -- Fabien Larouche
    [0x6D5F5243] = "facetat", -- Facetat
    [0x4EBEC5F4] = "farmer_ronny", -- Farmer Ronny
    [0xFBD93D93] = "farmer_wendy", -- Farmer Wendy
    [0xBEA1BB96] = "felipe", -- Felipe
    [0x672CB59C] = "felixtheten", -- Felixtheten
    [0x2D33CDE9] = "fire_marshal", -- Fire Marshal
    [0x96094E61] = "firewitch", -- Firewitch
    [0xC258BE43] = "florencio", -- Florencio
    [0xF1E1407E] = "floyd_martin", -- Floyd
    [0xADFBF1CC] = "francisco_delgado", -- Francisco
    [0x1BC25AB6] = "frank", -- Frank
    [0x9887E668] = "frankie_delight", -- Frankie Delight
    [0x336CA738] = "freddie", -- Freddie
    [0x9E6F59CC] = "gabriel", -- Gabriel
    [0xA847539D] = "gil_reynolds", -- Gil Reynolds
    [0x7559795F] = "giorgio_gallo", -- Giorgio
    [0xB73AF802] = "gustavo_herrera", -- Gustavo
    [0xF6C82D0C] = "benedict_halifax", -- Halifax
    [0xFC7B481C] = "hammerlady", -- Hammerlady
    [0x190E714D] = "hank", -- Hank
    [0x7473025A] = "hector_bookie", -- Hector Bookie
    [0xFF5A277F] = "herbert_watson", -- Herbert Watson
    [0x7E105942] = "hitman", -- Hitman
    [0x8F559A8B] = "homeowner", -- Homeowner
    [0xD2928521] = "hotel_bartender", -- Hotel Bartender
    [0x5C2EC584] = "hotelwoman", -- Hotelwoman
    [0x167608FB] = "iris", -- Iris
    [0x34DB9660] = "isabella", -- Isabella
    [0x387FCABB] = "jacki", -- Jacki
    [0x9D1B7DFA] = "jackson_strap", -- Jackson Strap
    [0xFA5E0088] = "jada_watts", -- Jada Watts
    [0x716046EB] = "jalen_wang", -- Jalen
    [0xC674335A] = "janet", -- Janet
    [0x54ABF111] = "janice", -- Janice
    [0x85B78ED9] = "jasir", -- Jasir
    [0x5EFB05E7] = "jaylah", -- Jaylah
    [0x5B4F77AD] = "jeff", -- Jeff
    [0xDAA6B347] = "chart_bachelor", -- Jeremy
    [0x4E04D1E1] = "jeremy", -- Jeremy #2
    [0xB70A631B] = "jerry_turner", -- Jerry Turner
    [0xE2D2E61D] = "jess", -- Jess
    [0xACCDAB46] = "jimmy_de_santa", -- Jimmy De Santa
    [0xFDFD1D3B] = "jimmy_speargunguy", -- Jimmy Speargunguy
    [0x5897EE6A] = "joe_lannuzzi", -- Joe Lannuzzi
    [0x8C4B2053] = "joey", -- Joey
    [0x3CCBBCFD] = "jordan", -- Jordan
    [0xF3674628] = "jose_bermudez", -- Jose Bermudez
    [0xFD7B98EB] = "judd_beavan", -- Judd
    [0xB670A572] = "justin_tipman", -- Justin Tipman
    [0x471F5EB6] = "kai", -- Kai
    [0x0EA927B3] = "kamal", -- Kamal
    [0x6AED4EDB] = "karim", -- Karim
    [0xFA934AE2] = "kat", -- Kat
    [0x4737F08F] = "kd", -- Kd
    [0x9B866484] = "kenny_brewster", -- Kenny Brewster
    [0x2F1BC892] = "kent_andrews", -- Kent Andrews
    [0xB44B1C9A] = "kent_paul", -- Kent Paul
    [0x945B0C1C] = "kenton_rees", -- Kenton
    [0x15F59002] = "kevin_kueh", -- Kevin Kueh
    [0x7DE02D39] = "kordell_grant", -- Kordell
    [0x40491572] = "chart_friend", -- Kyle
    [0xAAD30EC3] = "kyle", -- Kyle #2
    [0x08D7BFB4] = "lance_the_dancer", -- Lance The Dancer
    [0xFA3BD255] = "lavaughn", -- Lavaughn
    [0xDA17BA53] = "levi", -- Levi
    [0x4BD40ADD] = "lexy_campbell", -- Lexy
    [0x0CD55424] = "linda", -- Linda
    [0x948E15C3] = "liquid_wilson", -- Liquid Wilson
    [0x5BA13D15] = "little_sal", -- Little Sal
    [0x5795D02A] = "liz_jackson", -- Liz Jackson
    [0x8324A6F2] = "lorena_caminos", -- Lorena
    [0x0482EB58] = "lori", -- Lori
    [0x039F1429] = "lucia_dad", -- Lucia Dad
    [0x6A2F38BD] = "lucky_the_dancer", -- Lucky The Dancer
    [0x83635512] = "luis", -- Luis
    [0x6E07BB8E] = "maleek_rivers", -- Maleek Rivers
    [0xD997BDB9] = "mam_matthews", -- Mam
    [0xB3907738] = "mandy", -- Mandy
    [0x1BF64EE7] = "mangrove_hunter", -- Mangrove Hunter
    [0x9D940C24] = "manny_muscles", -- Manny
    [0x1C5FD4D0] = "manuel", -- Manuel
    [0xCDD94A13] = "marcel", -- Marcel
    [0xF60FEC44] = "marco", -- Marco
    [0x90CE237C] = "mario_the_dancer", -- Mario The Dancer
    [0x7A8C33DA] = "marissa_tercio", -- Marissa Tercio
    [0x3A6A9710] = "marta_ruiz", -- Marta
    [0x0E5A255B] = "marv_carpenter", -- Marv
    [0x02F3DDC5] = "maryam_ansari", -- Maryam Ansari
    [0xEDE0DC42] = "mattia", -- Mattia
    [0x2A69AB81] = "mendez", -- Méndez
    [0x9874889A] = "merman", -- Merman
    [0x811B1901] = "mia", -- Mia
    [0x0BBF5E5D] = "mike_jimenez", -- Mike Jimenez
    [0x3A843656] = "missy", -- Missy
    [0x47F8EBC5] = "mommy", -- Mommy
    [0x7516F1E9] = "monalisa", -- Monalisa
    [0xF5379A32] = "moses_watkins", -- Moses Watkins
    [0x3B499DEC] = "mister_mangrove", -- Mr. Mangrove
    [0x69F9D5FA] = "naked_john", -- Naked John
    [0x8AF1C140] = "nancy_buchanan", -- Nancy
    [0x764813B4] = "nate_bozer", -- Nate
    [0x887F0976] = "nicole", -- Nicole
    [0x423193D2] = "noah", -- Noah
    [0xAD79FF7F] = "nolan_crockett", -- Nolan Crockett
    [0xF4ECADD1] = "omar_dawoud", -- Omar
    [0x8B34C518] = "out_of_towner", -- Out Of Towner
    [0xFE52D30E] = "papa_audacity", -- Papa Audacity
    [0x3D84309F] = "parole_officer", -- Parole Officer
    [0x33F41EEB] = "party_exassist", -- Party Exassist
    [0xDDDC9C02] = "percy", -- Percy
    [0xA0F3B21D] = "pilot_pete", -- Pete
    [0x10A56C9D] = "pete_galecki", -- Pete Galecki
    [0xDFF2CD9C] = "petra_navarro", -- Petra
    [0x621B8C2E] = "phil_cassidy", -- Phil Cassidy
    [0xA33996DF] = "phil_jr", -- Phil Jr
    [0xF1AF2247] = "pisswasser_nein", -- Pisswasser Nein
    [0xC981F1F5] = "pooch", -- Pooch
    [0xDF672D36] = "pool_shark", -- Pool Shark
    [0x6ADC479A] = "president_russo", -- President Russo
    [0x168CA0AB] = "pricilla_pace", -- Pricilla
    [0xDAD9F94A] = "rafanavarro", -- Rafanavarro
    [0x9319160E] = "raina_koleva", -- Raina
    [0x95606662] = "randy_kozlov", -- Randy
    [0xDF951443] = "raul", -- Raul
    [0xF58999E5] = "raymond", -- Raymond
    [0x5B0825DD] = "rhonda", -- Rhonda
    [0x87BFC390] = "ricky_miller", -- Ricky
    [0x24EC3DE3] = "ricky_billysgang", -- Ricky (Billy's Gang)
    [0x9532C11B] = "rita", -- Rita
    [0xC98F9A00] = "rob_car_salesman", -- Rob Car Salesman
    [0xB950FAAF] = "rocky_chavez", -- Rocky
    [0x9D68D72E] = "roman_olson", -- Roman Olson
    [0xDA98953E] = "rosebud", -- Rosebud
    [0xA56697FA] = "rosella_gallo", -- Rosella Gallo
    [0x3E308A2C] = "roxy", -- Roxy
    [0x24445E05] = "royce", -- Royce
    [0x53E843CD] = "roscoe", -- Rudy
    [0xD799D824] = "runthagauntlet", -- RunThaGauntlet
    [0xA4CFCE56] = "sam_billysgang", -- Sam (Billy's Gang)
    [0xBFD25C45] = "sam_the_bookie", -- Sam the Bookie
    [0xA9F151E2] = "sandy", -- Sandy
    [0xBFEF7B56] = "diego_lamora", -- Santiago
    [0x5851F59A] = "santiago_lamora", -- Santiago #2
    [0xDC6956C0] = "santino", -- Santino
    [0xBE2A9A58] = "savon", -- Savon
    [0x4A502DB8] = "scarlet_sun", -- Scarlet Sun
    [0x85DE3DE1] = "selina", -- Selina
    [0xB225274A] = "shane", -- Shane
    [0x8CA57B92] = "shanese", -- Shanese
    [0x183DD48B] = "shirley_baker", -- Shirley Baker
    [0xE9889B89] = "skinny", -- Skinny
    [0xB8F17FBE] = "sparky", -- Sparky
    [0x048B6BDE] = "statewide_attorney", -- Statewide Attorney
    [0xBCA90835] = "stefanie", -- Stefanie
    [0xD7427C79] = "swamp_witch", -- Swamp Witch
    [0xD10EB866] = "sweat_juicy", -- Sweat Juicy
    [0xB29A91FF] = "tal_bu", -- Tal Bu
    [0xB2542BD8] = "tal_dj_bd", -- Tal DJ Bd
    [0xF00C83F0] = "tal_dj_sj", -- Tal DJ Sj
    [0xDC519808] = "tal_kb", -- Tal Kb
    [0xE368E75F] = "tal_sk", -- Tal Sk
    [0x4ED9E2FB] = "tal_sr", -- Tal Sr
    [0x01D960A9] = "terro", -- Terro
    [0x62F52AFE] = "the_destroyer", -- The Destroyer
    [0xE06E00EB] = "the_hitman", -- The Hitman
    [0x1F112BE0] = "the_president", -- The President
    [0x3033B00F] = "theimmigrator", -- Theimmigrator
    [0x2E97A026] = "theo", -- Theo
    [0xA463C443] = "thiago", -- Thiago
    [0xDDB4734B] = "todd_bancroft", -- Todd Bancroft
    [0xFF530693] = "tub_drummer", -- Tub Drummer
    [0x7EC539C2] = "tyler", -- Tyler
    [0xF4307F63] = "tyrone_havenall", -- Tyrone Havenall
    [0xA2E08B1C] = "tyrone_russo", -- Tyrone Russo
    [0x38498DD7] = "valentina", -- Valentina
    [0x634536DA] = "vanessa", -- Vanessa
    [0xE4A0783A] = "vicki", -- Vicki
    [0xEAB01790] = "vinny_capsik", -- Vinny
    [0xEB846F47] = "viper", -- Viper
    [0xCB2DB98B] = "vypertec", -- Vypertec
    [0x27EA69A5] = "wade_howard", -- Wade
    [0x886BAA9C] = "watchdealer", -- Watchdealer
    [0xA00AAF95] = "wax", -- Wax
    [0x88263A0F] = "wesley_simmons", -- Wesley Simmons
    [0x902DA9B0] = "wyman", -- Wyman
    [0xEDAB10D3] = "y_valet_svr", -- Y Valet Svr
    [0xC9E3215F] = "yago_jimenez", -- Yago
    [0x891444AC] = "yasmani_cabrera", -- Yasmani Cabrera
    [0xD8ECAA4C] = "yolanda", -- Yolanda
    [0x0ED24750] = "yvonne", -- Yvonne
    [0xD9567A91] = "zach", -- Zach
    [0x13384057] = "zaria_luckett", -- Zaria
    [0x3D56C1D2] = "zeek", -- Zeek
}

local CONTEXT_CHECK_SECONDS = 0.1
local VOICE_CHECK_SECONDS = 1.0
local context_accum = 0.0
local voice_accum = 0.0
local last_ped = nil
local last_model = 0
local last_voice = ""
local last_identity = 0
local logged_model = false
local logged_native_identity = 0
local pending_context_reset = false
local deferred_reset_logged = false
local logged_guard_failure: { [string]: boolean } = {}

local function log(msg: string)
    if vise and vise.log then
        vise.log("ProtagonistVoice: " .. msg)
    end
end

local function resolve_voice(ped: any, char_hash: number): string?
    local ok_m64, m64 = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", ped)
    local ok_m32, m32 = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u32", ped)
    if not logged_model then
        logged_model = true
        log(string.format("ped model probe: u64=%s(%s) u32=%s(%s) char=0x%08X", tostring(ok_m64), ok_m64 and string.format("0x%X", m64 or 0) or tostring(m64), tostring(ok_m32), ok_m32 and string.format("0x%08X", m32 or 0) or tostring(m32), char_hash))
    end
    -- A complete-model swap only changes appearance. Keep the game's current
    -- playable identity authoritative so Lucia/Jason retain their voice,
    -- subtitle and facial-animation tracks.
    -- Never replace it with an ambient NPC voice: event scripts, subtitles,
    -- audio and lip-sync all resolve the protagonist through that identity.
    if (char_hash == PERSCHAR_LUCIA or char_hash == PERSCHAR_JASON) and logged_native_identity ~= char_hash then
        logged_native_identity = char_hash
        log(string.format("preserving native playable voice for char=0x%08X", char_hash))
    end
    return nil
end

local function speech_or_conversation_active(ped: any): (boolean, string?)
    local checks = {
        -- Phone calls, story conversations and ordinary two-ped conversations.
        "AUDIO::_IS_ANY_SPEECH_OR_CONVERSATION_PLAYING",
        -- Scripted main-story and side-mission conversations, including gaps between lines.
        "AUDIO::_IS_ANY_SCRIPTED_CONVERSATION_ONGOING",
        "AUDIO::_IS_ANY_SCRIPTED_CONVERSATION_PLAYING",
        -- Local speech and world-positioned pedestrian speech.
        "AUDIO::IS_ANY_SPEECH_PLAYING",
        "AUDIO::IS_ANY_POSITIONAL_SPEECH_PLAYING",
    }
    for _, native_name in ipairs(checks) do
        local ok, playing = pcall(vise.native.call, native_name, "->b")
        if ok and playing == true then
            return true, native_name
        end
        if not ok and not logged_guard_failure[native_name] then
            logged_guard_failure[native_name] = true
            log(string.format("audio guard unavailable (%s): %s", native_name, tostring(playing)))
        end
    end
    local ok_ambient, ambient_playing = pcall(
        vise.native.call,
        "AUDIO::IS_AMBIENT_SPEECH_PLAYING",
        "h->b",
        ped
    )
    if ok_ambient and ambient_playing == true then
        return true, "AUDIO::IS_AMBIENT_SPEECH_PLAYING"
    end
    if not ok_ambient and not logged_guard_failure["AUDIO::IS_AMBIENT_SPEECH_PLAYING"] then
        logged_guard_failure["AUDIO::IS_AMBIENT_SPEECH_PLAYING"] = true
        log(
            "audio guard unavailable (AUDIO::IS_AMBIENT_SPEECH_PLAYING): "
                .. tostring(ambient_playing)
        )
    end
    return false, nil
end

local function read_player_identity()
    local ok_p, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_p or not vise.native.handle_valid(ped) then
        return nil, nil, nil
    end
    local ok_m, model = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u32", ped)
    if not ok_m or type(model) ~= "number" then
        return nil, nil, nil
    end
    local ok_c, char_hash = pcall(vise.native.call, "PLAYER::_GET_PLAYER_CHARACTER_HASH", "i32->u32", 0)
    if not ok_c or type(char_hash) ~= "number" then
        return nil, nil, nil
    end
    return ped, model, char_hash
end

local function refresh_context_between_conversations(
    ped: any,
    model: number,
    char_hash: number
): boolean
    local changed = ped ~= last_ped or model ~= last_model or char_hash ~= last_identity
    if changed then
        last_ped = ped
        last_model = model
        last_identity = char_hash
        log(
            string.format(
                "observing playable action-point identity (model=0x%08X identity=0x%08X)",
                model,
                char_hash
            )
        )
    end
    -- Action-point setters take a Ped handle and event-owned presentation hashes.
    -- This worker only observes the playable identity; the DLL owns the narrow
    -- model-query compatibility scope.
    return false
end

vise.on_tick(function(dt: number)
    context_accum += dt
    voice_accum += dt
    if context_accum < CONTEXT_CHECK_SECONDS and voice_accum < VOICE_CHECK_SECONDS then
        return
    end
    if not vise.native or not vise.native.available() then
        return
    end
    local ped, model, char_hash = read_player_identity()
    if ped == nil or model == nil or char_hash == nil then
        return
    end

    if context_accum >= CONTEXT_CHECK_SECONDS then
        context_accum = 0.0
        refresh_context_between_conversations(ped, model, char_hash)
    end

    if voice_accum < VOICE_CHECK_SECONDS then
        return
    end
    voice_accum = 0.0
    if pending_context_reset or speech_or_conversation_active(ped) then
        return
    end
    -- Voice, subtitles and lip-sync remain entirely owned by the game. This worker
    -- only observes identity changes and never writes action-point state.
end)
