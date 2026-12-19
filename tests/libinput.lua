-- Run from the repository root with Lua 5.4. No access to /dev/input required.
evdev = { BTN_RIGHT=0x10111, BTN_LEFT=0x10110, REL_X=0x20000,
          REL_Y=0x20001, REL_MISC=0x20009, REL_WHEEL=0x20008 }
libinput = {}
function libinput:register(versions) assert(versions[1] == 1) end
function libinput:connect(event, callback) self[event] = callback end
dofile("packaging/libinput/80-arcglyph.lua")

local function device(name, relay)
    local d = {}
    function d:name() return name end
    function d:info()
        if relay then return {bustype=6, vid=0x4152, pid=1} end
        return {bustype=3, vid=0x1234, pid=0xabcd}
    end
    function d:usages()
        return {[evdev.BTN_RIGHT]=true, [evdev.REL_X]=true,
                [evdev.REL_Y]=true, [evdev.REL_MISC]=relay}
    end
    function d:connect(event, callback) self[event] = callback end
    function d:disconnect(event) self[event] = nil end
    function d:remove() self["device-removed"](self) end
    function d:send(...)
        local frame = {...}
        local cb = self["evdev-frame"]
        return (cb and cb(self, frame, 0)) or frame
    end
    libinput["new-evdev-device"](d)
    return d
end

local name = "arcglyph-right:0003:1234:abcd:Mouse"
local press = {usage=evdev.BTN_RIGHT, value=1}
local release = {usage=evdev.BTN_RIGHT, value=0}
local x = {usage=evdev.REL_X, value=-3}
local y = {usage=evdev.REL_Y, value=4}
local wheel = {usage=evdev.REL_WHEEL, value=1}
local left = {usage=evdev.BTN_LEFT, value=1}

local mouse = device("Mouse")
local unrelated = device("Other")
assert(mouse:send(press)[1] == press)
local a = device(name, true)
assert(mouse:send(release)[1] == release)
assert(unrelated:send(press)[1] == press)
local frame = mouse:send(x, press, y, wheel, left)
assert(#frame == 4 and frame[1] == x and frame[2] == y
       and frame[3] == wheel and frame[4] == left)
assert(#mouse:send(release) == 0)
assert(#mouse:send(press, release) == 0)
for _, value in ipairs({1, -1}) do
    local click = a:send({usage=evdev.REL_MISC, value=value})
    assert(#click == 1 and click[1].usage == evdev.BTN_RIGHT)
    assert(click[1].value == (value == 1 and 1 or 0))
end

local b = device(name, true)
local second = device("Mouse")
a:remove()
assert(#second:send(press) == 0)
mouse:remove()
b:remove()
assert(not second["evdev-frame"])
assert(second:send(press)[1] == press)
assert(second:send(release)[1] == release)
second:remove()
unrelated:remove()
print("libinput relay tests passed")
