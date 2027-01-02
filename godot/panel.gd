## The paged panel of the client: left and right change its page. A page is a list in which one
## row is marked, a child of the node `Tabs`, and the name of its node is its title. The panel takes
## no input itself: `main.gd` turns its pages, moves its mark, opens and closes it and does what is
## chosen, and `take_off.gd` opens it at the page of the landing, so that a press does one thing. A page may
## open it again on itself after a choice (`trips_page.gd`, `jump_page.gd`, `ship_page.gd`).
extends PanelContainer

const Overlay := preload("res://overlay.gd")

## The size of the letters of a title, and the room on each side of it: eight titles fit the panel
## with them (ADR 0016, M4).
const TITLE_SIZE := 12
const TITLE_ROOM := 3

@onready var tabs: TabContainer = $Tabs


class Page extends ItemList:
	func _init() -> void:
		custom_minimum_size = Vector2(376, 300)
		# With the focus Godot would move the mark too: Page Down does so.
		focus_mode = Control.FOCUS_NONE


	## Puts in the rows anew, as the panel opens. Says whether the core gave an answer for them.
	func fill() -> bool:
		return true


	## Does what the choice of a row asks. Says whether the frame goes on.
	func choose(_row: int) -> bool:
		return true


func _ready() -> void:
	Overlay.dress(self)
	# A click could take the focus to the titles, and the keys would then turn the pages twice.
	tabs.tab_focus_mode = Control.FOCUS_NONE
	tabs.add_theme_stylebox_override("panel", StyleBoxEmpty.new())
	tabs.add_theme_font_size_override("font_size", TITLE_SIZE)
	# The box of a title under a mouse counts for the room too, also with no mouse there.
	for state: String in ["tab_selected", "tab_unselected", "tab_hovered"]:
		var box: StyleBox = tabs.get_theme_stylebox(state).duplicate()
		box.content_margin_left = TITLE_ROOM
		box.content_margin_right = TITLE_ROOM
		tabs.add_theme_stylebox_override(state, box)


## Opens on the first page, with the first row of each page marked. Stays closed if no page has an
## answer of the core.
func open() -> void:
	var answered := false
	for list: Page in tabs.get_children():
		if list.fill():
			answered = true
		if list.item_count > 0:
			list.select(0)
			list.ensure_current_is_visible()
	tabs.current_tab = 0
	visible = answered


func page() -> Page:
	return tabs.get_current_tab_control()


## Turns so many pages to the right, and no farther than the first or the last one.
func turn(pages: int) -> void:
	tabs.current_tab = clampi(tabs.current_tab + pages, 0, tabs.get_tab_count() - 1)


## Moves the mark so many rows down, and no farther than an end of the list.
func move(rows: int) -> void:
	var list := page()
	var marked := list.get_selected_items()
	if not marked.is_empty():
		list.select(clampi(marked[0] + rows, 0, list.item_count - 1))
		list.ensure_current_is_visible()


## Closes the panel and does what the marked row asks. Says whether the frame goes on.
func choose() -> bool:
	hide()
	var list := page()
	var marked := list.get_selected_items()
	return marked.is_empty() or list.choose(marked[0])
