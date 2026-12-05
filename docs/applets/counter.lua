-- Counter: L1 adds one, L2 removes one, L3 resets.
-- Copy this file into the G Nexus applets folder, then press RELOAD in the settings.

local n = 0

return {
  title = { en = "Counter", fr = "Compteur", de = "Zähler", it = "Contatore", es = "Contador" },

  -- the labels can change: "-1" and "RESET" only when there is something to remove
  keys = function(ctx)
    return { "+1", n > 0 and "-1" or "", n > 0 and "RESET" or "", "" }
  end,

  key = function(k, ctx)
    if k == 1 then n = n + 1
    elseif k == 2 and n > 0 then n = n - 1
    elseif k == 3 then n = 0
    end
  end,

  draw = function(lcd, ctx)
    lcd:header("COUNTER", ctx.profile)
    lcd:center(12, tostring(n), 3)
  end,
}
