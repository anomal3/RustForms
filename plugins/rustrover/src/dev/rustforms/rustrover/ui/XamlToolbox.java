package dev.rustforms.rustrover.ui;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.awt.BorderLayout;
import java.awt.Component;
import java.awt.Font;
import java.awt.datatransfer.StringSelection;
import java.awt.datatransfer.Transferable;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.util.HashMap;
import java.util.Map;
import javax.swing.BorderFactory;
import javax.swing.DefaultListCellRenderer;
import javax.swing.DefaultListModel;
import javax.swing.Icon;
import javax.swing.JComponent;
import javax.swing.JList;
import javax.swing.JPanel;
import javax.swing.JScrollPane;
import javax.swing.ListSelectionModel;
import javax.swing.TransferHandler;

/** Элементы RustXaml: перетащить на окно, щёлкнуть здесь и там либо щёлкнуть дважды. */
public final class XamlToolbox extends JPanel {
    /** Строка списка; без пояснения — заголовок группы. */
    private record Item(String name, String title, String doc) {
        boolean isGroup() {
            return doc == null;
        }
    }

    /** Значки тех же вещей из дизайнера форм. */
    private static final Map<String, String> ICONS = Map.ofEntries(
            Map.entry("TextBlock", "Label"), Map.entry("HyperlinkButton", "LinkLabel"), Map.entry("Slider", "TrackBar"),
            Map.entry("Image", "PictureBox"), Map.entry("DataGrid", "DataGridView"), Map.entry("Menu", "MenuStrip"),
            Map.entry("NumberBox", "NumericUpDown"), Map.entry("DatePicker", "DateTimePicker"),
            Map.entry("Calendar", "DateTimePicker"), Map.entry("TimePicker", "Timer"), Map.entry("StatusBar", "StatusStrip"),
            Map.entry("ToolBar", "ToolStrip"), Map.entry("AutoSuggestBox", "ComboBox"), Map.entry("RichTextBox", "TextBox"),
            Map.entry("SplitView", "SplitContainer"), Map.entry("GridSplitter", "SplitContainer"), Map.entry("UniformGrid", "DataGridView"),
            Map.entry("NavigationView", "ListBox"), Map.entry("NavigationViewItem", "ListBox"), Map.entry("Expander", "GroupBox"),
            Map.entry("DataGridTextColumn", "DataGridView"), Map.entry("DataGridCheckBoxColumn", "CheckBox"),
            Map.entry("TabItem", "TabPage"), Map.entry("Border", "GroupBox"), Map.entry("StackPanel", "ToolStrip"),
            Map.entry("Grid", "SplitContainer"), Map.entry("Canvas", "Panel"), Map.entry("DockPanel", "SplitPanel"),
            Map.entry("WrapPanel", "Panel"), Map.entry("ScrollViewer", "Panel"), Map.entry("ToggleButton", "Button"),
            Map.entry("RepeatButton", "Button"), Map.entry("PasswordBox", "TextBox"), Map.entry("ItemsControl", "ListBox"),
            Map.entry("ToggleSwitch", "CheckBox"), Map.entry("ProgressRing", "Timer"), Map.entry("MenuItem", "MenuStrip"));

    private final DefaultListModel<Item> items = new DefaultListModel<>();
    private final JList<Item> list = new JList<>(items);
    private final XamlModel model;
    private JsonArray shown;

    public XamlToolbox(XamlModel model) {
        super(new BorderLayout());
        list.setSelectionMode(ListSelectionModel.SINGLE_SELECTION);
        list.setFixedCellHeight(26);
        Map<String, Icon> icons = new HashMap<>();
        list.setCellRenderer(new DefaultListCellRenderer() {
            @Override
            public Component getListCellRendererComponent(JList<?> owner, Object value, int index,
                                                          boolean selected, boolean focused) {
                Item item = (Item) value;
                boolean group = item.isGroup();
                super.getListCellRendererComponent(owner, item.title(), index, selected && !group, focused && !group);
                setIcon(group ? null : icons.computeIfAbsent(item.name(), n -> ToolIcon.load(ICONS.getOrDefault(n, n.contains(":") ? "Panel" : n))));
                setIconTextGap(8);
                setFont(owner.getFont().deriveFont(group ? Font.BOLD : Font.PLAIN));
                setToolTipText(item.doc());
                // Без значка подпись всё равно стоит вровень с остальными.
                setBorder(BorderFactory.createEmptyBorder(0, group ? 8 : getIcon() == null ? 36 : 12, 0, 8));
                return this;
            }
        });
        list.setDragEnabled(true);
        list.setTransferHandler(new TransferHandler() {
            @Override
            public int getSourceActions(JComponent c) {
                return COPY;
            }

            @Override
            protected Transferable createTransferable(JComponent c) {
                Item item = list.getSelectedValue();
                return item == null || item.isGroup() ? null : new StringSelection(XamlCanvas.DRAG_PREFIX + item.name());
            }
        });
        list.addListSelectionListener(e -> {
            Item item = list.getSelectedValue();
            if (!e.getValueIsAdjusting() && item != null) {
                model.setTool(item.isGroup() ? null : item.name());
            }
        });
        list.addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                Item item = list.getSelectedValue();
                if (e.getClickCount() == 2 && item != null && !item.isGroup()) {
                    model.append(item.name());
                }
            }
        });
        model.listen(() -> {
            if (model.tool() == null) {
                list.clearSelection();
            }
        });
        this.model = model;
        refresh();
        add(new JScrollPane(list));
    }

    /** Перечитывает список: в проекте мог появиться свой контрол. */
    public void refresh() {
        model.toolbox(this::fill);
    }

    private void fill(JsonArray groups) {
        if (groups.equals(shown)) {
            return;
        }
        shown = groups;
        items.clear();
        for (JsonElement g : groups) {
            JsonObject group = g.getAsJsonObject();
            String name = group.get("name").getAsString();
            items.addElement(new Item(name, name, null));
            for (JsonElement i : group.getAsJsonArray("items")) {
                JsonObject item = i.getAsJsonObject();
                String type = item.get("type").getAsString();
                String title = item.has("title") ? item.get("title").getAsString() : type;
                items.addElement(new Item(type, title, item.get("doc").getAsString()));
            }
        }
    }
}
