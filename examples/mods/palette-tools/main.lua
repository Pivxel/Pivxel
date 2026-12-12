-- Palette Tools: plain Lua logic on top of Pivxel's tools.

-- "#RRGGBB" or "#RRGGBBAA" -> perceived brightness from 0 to 255.
local function brightness(hex)
  local h = hex:gsub("#", "")
  local r = tonumber(h:sub(1, 2), 16) or 0
  local g = tonumber(h:sub(3, 4), 16) or 0
  local b = tonumber(h:sub(5, 6), 16) or 0
  return 0.299 * r + 0.587 * g + 0.114 * b
end

local function current_palette()
  return pivxel.run_tool("get_canvas_state", { include_pixels = false }).palette
end

pivxel.add_menu_command("Sort palette dark to light", function()
  local colors = current_palette()
  table.sort(colors, function(a, b) return brightness(a) < brightness(b) end)
  pivxel.run_tool("set_palette", { colors = colors })
  pivxel.show_status("Sorted " .. #colors .. " colors by brightness")
end, { tooltip = "Reorders the palette swatches from darkest to lightest" })

pivxel.add_menu_command("Reverse palette", function()
  local colors = current_palette()
  local reversed = {}
  for i = #colors, 1, -1 do
    table.insert(reversed, colors[i])
  end
  pivxel.run_tool("set_palette", { colors = reversed })
  pivxel.show_status("Reversed " .. #colors .. " colors")
end)
