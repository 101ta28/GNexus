-- CPU graph: the processor load of the last 40 seconds, drawn pixel by pixel.

local history = {}      -- one value (0-100) per second, oldest first
local last_second = -1

return {
  title = { en = "CPU graph", fr = "Graphe CPU", de = "CPU-Verlauf", it = "Grafico CPU", es = "Gráfico CPU" },

  draw = function(lcd, ctx)
    -- one sample per second (draw is called 4 times a second)
    local second = math.floor(ctx.ms / 1000)
    if second ~= last_second then
      last_second = second
      table.insert(history, ctx.cpu)
      if #history > 40 then table.remove(history, 1) end
    end

    lcd:header("CPU", string.format("%d%%", math.floor(ctx.cpu + 0.5)))
    -- frame of the graph: 160 x 33 pixels under the header
    local top, height = 10, 32
    lcd:rect(0, top, 160, height + 1)
    for i, v in ipairs(history) do
      local h = math.floor(v * (height - 2) / 100 + 0.5)
      local x = 160 - 4 * (#history - i + 1)
      lcd:rect(x, top + height - h, 3, h, true) -- filled bar
    end
  end,
}
