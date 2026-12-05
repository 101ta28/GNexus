-- Dice: L1 rolls one six-sided die, L2 two of them, L3 a twenty-sided one.

local result, label = nil, ""

local function roll(sides) return math.random(1, sides) end

return {
  title = { en = "Dice", fr = "Dés", de = "Würfel", it = "Dadi", es = "Dados" },
  keys = { "1D6", "2D6", "1D20", "" },

  key = function(k, ctx)
    if k == 1 then result, label = roll(6), "1D6"
    elseif k == 2 then
      local a, b = roll(6), roll(6)
      result, label = a + b, string.format("2D6  %d+%d", a, b)
    elseif k == 3 then result, label = roll(20), "1D20"
    end
  end,

  draw = function(lcd, ctx)
    lcd:header("DICE", label)
    if result then
      lcd:center(12, tostring(result), 3)
    else
      lcd:center(18, "L1 / L2 / L3")
    end
  end,
}
