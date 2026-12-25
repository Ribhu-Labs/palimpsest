## The readouts over the view, each on a line of its own with a thin rule under it.
extends PanelContainer

const Palette := preload("res://palette.gd")

const CAPTIONS: Array[String] = [
	"No game", "Time", "Body", "Gravity", "Position", "Carried", "In reach", "Market", "News",
	"Anomaly", "Step", "Refused", "Saved", "Loaded", "Near", "Ground", "Sky", "Pieces",
	"Narrator",
]
## The most rows of a line whose text can be long in a game that goes well but for one file (ADR 0016,
## D8). The rest is cut.
const ROWS: Dictionary[String, int] = {"Carried": 1, "Pieces": 3, "Narrator": 3}

var readouts: Dictionary[String, Label] = {}

var _lines := VBoxContainer.new()


func _ready() -> void:
	dress(self)
	add_child(_lines)
	# So that the order of the lines does not depend on which of them has a text first.
	for caption: String in CAPTIONS:
		readouts[caption] = _add_line()
		show_readout(caption, "")
	for caption: String in ROWS:
		readouts[caption].max_lines_visible = ROWS[caption]
		readouts[caption].text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS


## The look of each panel over the view.
static func dress(panel: PanelContainer) -> void:
	var face := SystemFont.new()
	face.font_names = PackedStringArray(["Monospace"])
	panel.theme = Theme.new()
	panel.theme.default_font = face
	panel.theme.default_font_size = 15
	var back := StyleBoxFlat.new()
	back.bg_color = Color(Palette.GRAPHITE, 0.8)
	back.set_content_margin_all(12)
	panel.add_theme_stylebox_override("panel", back)


## An empty text takes the line away.
func show_readout(caption: String, text: String) -> void:
	readouts[caption].text = "%-10s%s" % [caption.to_upper(), text]
	readouts[caption].visible = text != ""


func _add_line() -> Label:
	var rule := StyleBoxFlat.new()
	rule.draw_center = false
	rule.border_color = Palette.BARE_METAL
	rule.border_width_bottom = 1
	rule.set_content_margin_all(4)
	var line := Label.new()
	line.add_theme_stylebox_override("normal", rule)
	line.add_theme_color_override("font_color", Palette.WARM_WHITE)
	line.custom_minimum_size.x = 520
	line.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_lines.add_child(line)
	return line
