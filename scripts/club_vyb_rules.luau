--!strict
-- Club VYB rules v1.5: no jumping, no running and no weapons inside the club, and the club's icon on the map.
-- Off while the Headliners mission is loaded. Nothing is written to the save.
local GameUI = require("game_ui")
local call = vise.native.call

local BOX = { 1940.0, 2040.0, 1122.0, 1202.0, 0.0, 13.0 } -- x, y, z limits of the club
local UNARMED = 0x5595784F
local WALK = 1.0
local MISSION = vise.joaat("clublaunchparty")
local ENTRANCE = { x = 1938.50, y = 1155.50, z = 4.25 }
local CLUB_STYLE = 0x92C1A9E3
local VYB_LOGO = vise.joaat("blip_location_nightclub_vyb")
local VYB_PLACE = 0x9864A5FC -- the club in the game's own list of places; also the text label "VYB"
local BLOCKED: { number } = {}
for _, n in ipairs({
    "JUMP", "SPRINT", "TOGGLE_HOLSTER", "DRAW_WEAPON", "NEXT_WEAPON", "PREV_WEAPON", "SELECT_NEXT_WEAPON",
    "SELECT_PREV_WEAPON", "SELECT_WEAPON_MELEE", "SELECT_WEAPON_HANDGUN",
}) do
    table.insert(BLOCKED, vise.joaat("INPUT_" .. n))
end

local capped: string? = nil -- the ped whose speed is limited
local inside_before = false
local blip: number? = nil
local blip_wait = 2.0
local blip_tries = 0
local check_wait = 3.0
local tied = false
local gone_checks = 0 -- empty answers in a row
local blip_age = 0.0

local function get(name: string, sig: string, ...: any): any
    local ok, v = pcall(call, name, sig, ...)
    return if ok then v else nil
end

local function free_speed()
    if capped and vise.native.handle_valid(capped) then
        pcall(call, "PED::_CLEAR_PED_MAX_MOVE_BLEND_RATIO", "h->", capped)
    end
    capped = nil
end

-- Asks the club-vyb-screens plugin (v0.3.24+) to tie the icon to the club in the game's list of places, so the
-- map shows the game's own card (name, description, features). Without the plugin the call does nothing.
local function tie_to_place(id: number)
    pcall(call, "GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY", "i32,u32,i32->b", 0x565942, 0xDE000000 + id, -1)
end

-- the game's own club icon: the style all its clubs share, with the VYB logo from the game's files
local function make_blip()
    blip_tries += 1
    local id, err = GameUI.map.blip(ENTRANCE, { style = CLUB_STYLE, sprite = VYB_LOGO, label = VYB_PLACE })
    blip = id
    vise.log(string.format("[VYBRules] map icon: blip=%s %s", tostring(id), tostring(err or "")))
end

vise.on_tick(function(dt_raw: number)
    local dt = if type(dt_raw) == "number" and dt_raw > 0 then dt_raw else 0.016
    if dt > 1 then
        dt /= 1000
    end
    local me = get("PLAYER::PLAYER_PED_ID", "->h")
    if type(me) ~= "string" or not vise.native.handle_valid(me) then
        return
    end
    check_wait -= dt
    if blip and check_wait <= 0 then
        check_wait = 3.0
        local ok_b, bx, by = pcall(call, "MAP::GET_BLIP_COORDS", "i32->v3", blip)
        if ok_b and bx == 0 and by == 0 then
            -- one empty answer can be a loading hiccup; three in a row mean the icon is gone (a loaded save)
            gone_checks += 1
            if gone_checks >= 3 then
                tie_to_place(0)
                GameUI.map.remove_blip(blip)
                blip, blip_wait, gone_checks, tied = nil, 2.0, 0, false
            end
        elseif ok_b then
            gone_checks = 0
            blip_age += 3.0
            if blip_age >= 60 then
                blip_tries = 0 -- it lasted, so the next loss is a new event, not a loop
            end
            tie_to_place(blip)
            local now = get("MISC::_FIND_BLIP_LOCATION", "i32->u32", blip) == VYB_PLACE
            if now ~= tied then
                tied = now
                vise.log("[VYBRules] map card " .. (if now then "on" else "off"))
            end
        end
    end
    if not blip and blip_tries < 5 then
        blip_wait -= dt
        if blip_wait <= 0 then
            blip_wait = 5.0 * 2 ^ blip_tries
            blip_age = 0.0
            make_blip()
        end
    end
    local ok, x, y, z = pcall(call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", me, true)
    local inside = ok and type(x) == "number" and x > BOX[1] and x < BOX[2] and y > BOX[3] and y < BOX[4] and z > BOX[5] and z < BOX[6]
        and get("SCRIPT::HAS_SCRIPT_WITH_NAME_HASH_LOADED", "u32->b", MISSION) ~= true
    if inside ~= inside_before then
        inside_before = inside
        vise.log("[VYBRules] rules " .. (if inside then "on" else "off"))
    end
    if not inside then
        free_speed()
        return
    end
    for _, c in ipairs(BLOCKED) do
        pcall(call, "PAD::DISABLE_CONTROL_ACTION", "i32,u32,b->", 0, c, false)
    end
    if capped ~= me then
        free_speed()
    end
    capped = me
    pcall(call, "PED::SET_PED_MAX_MOVE_BLEND_RATIO", "h,f32->", me, WALK)
    -- a weapon from the weapon wheel, or one already in hand at the door, goes away at once
    if get("WEAPON::IS_PED_ARMED", "h,i32->b", me, 7) == true then
        pcall(call, "WEAPON::SET_CURRENT_PED_WEAPON", "h,u32,b,b,b,b,i32->", me, UNARMED, false, false, false, false, 4)
    end
end)

vise.on_unload(function()
    free_speed()
    if blip then
        tie_to_place(0)
        GameUI.map.remove_blip(blip)
    end
end)
vise.log("[VYBRules] v1.5 loaded")
