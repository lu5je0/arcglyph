-- Only filter BTN_RIGHT for a mouse with a live ArcGlyph relay.
libinput:register({1})

local sources = {}
local relays = {}
local prefix = "arcglyph-right:"

local function filter_right()
    local held = false
    return function(_, frame)
        local i, changed = 1, false
        while i <= #frame do
            local event = frame[i]
            if event.usage == evdev.BTN_RIGHT and (held or event.value == 1) then
                -- If a press predated the relay, its release must pass through.
                held = event.value ~= 0
                table.remove(frame, i)
                changed = true
            else
                i = i + 1
            end
        end
        if changed then return frame end
    end
end

local function attach_relay(device, target)
    relays[target] = (relays[target] or 0) + 1
    if relays[target] == 1 then
        for mouse in pairs(sources[target] or {}) do
            mouse:connect("evdev-frame", filter_right())
        end
    end
    device:connect("device-removed", function()
        relays[target] = relays[target] - 1
        if relays[target] == 0 then
            relays[target] = nil
            for mouse in pairs(sources[target] or {}) do
                mouse:disconnect("evdev-frame")
            end
        end
    end)
    -- Without the plugin, these pulses must not generate duplicate clicks.
    device:connect("evdev-frame", function(_, frame)
        for _, event in ipairs(frame) do
            if event.usage == evdev.REL_MISC then
                return {{usage = evdev.BTN_RIGHT, value = event.value > 0 and 1 or 0}}
            end
        end
    end)
end

libinput:connect("new-evdev-device", function(device)
    local caps = device:usages()
    if not (caps[evdev.BTN_RIGHT] and caps[evdev.REL_X] and caps[evdev.REL_Y]) then
        return
    end
    local info, name = device:info(), device:name()
    if info.bustype == 6 and info.vid == 0x4152 and info.pid == 1
            and name:sub(1, #prefix) == prefix and caps[evdev.REL_MISC] then
        attach_relay(device, name:sub(#prefix + 1))
        return
    end

    -- Match the bus, vendor, product and name encoded by RightRelay::new.
    local id = string.format("%04x:%04x:%04x:%s", info.bustype, info.vid, info.pid, name)
    sources[id] = sources[id] or {}
    sources[id][device] = true
    if relays[id] then device:connect("evdev-frame", filter_right()) end
    device:connect("device-removed", function()
        sources[id][device] = nil
        if not next(sources[id]) then sources[id] = nil end
    end)
end)
