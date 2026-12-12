-- Face the Other Way: mirror the active layer in every frame, so a character
-- walking right walks left. One Ctrl+Z undoes the whole thing.

local function flip_all(axis)
  local state = pivxel.run_tool("get_canvas_state", { include_pixels = false })
  for frame = 0, state.frame_count - 1 do
    pivxel.run_tool("select_frame", { index = frame })
    pivxel.run_tool("flip_layer", { axis = axis })
  end
  pivxel.run_tool("select_frame", { index = state.active_frame })
  return state.frame_count
end

pivxel.add_menu_command("Face left/right (all frames)", function()
  local n = flip_all("x")
  pivxel.show_status("Flipped " .. n .. " frame(s) left/right")
end, { tooltip = "Mirror the active layer horizontally in every frame" })

pivxel.add_menu_command("Flip upside down (all frames)", function()
  local n = flip_all("y")
  pivxel.show_status("Flipped " .. n .. " frame(s) upside down")
end, { tooltip = "Mirror the active layer vertically in every frame" })
