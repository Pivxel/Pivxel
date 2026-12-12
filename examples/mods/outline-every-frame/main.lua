-- Outline Every Frame: one click outlines the active layer in all frames.
-- run_tool calls the same tools Claude uses; see "MCP Tool Reference" in the README.

local OUTLINE = "#2B2D42"

pivxel.add_menu_command("Outline every frame", function()
  local state = pivxel.run_tool("get_canvas_state", { include_pixels = false })
  local start = state.active_frame

  -- Frames are numbered from 0 in tools.
  for frame = 0, state.frame_count - 1 do
    pivxel.run_tool("select_frame", { index = frame })
    pivxel.run_tool("outline", { hex = OUTLINE })
  end

  pivxel.run_tool("select_frame", { index = start })
  pivxel.show_status("Outlined " .. state.frame_count .. " frame(s)")
end, {
  shortcut = "Ctrl+Shift+L",
  tooltip = "Adds a " .. OUTLINE .. " outline around every shape on the active layer, in every frame",
})
