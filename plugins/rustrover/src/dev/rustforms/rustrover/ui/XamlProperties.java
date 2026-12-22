package dev.rustforms.rustrover.ui;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.awt.BorderLayout;
import java.awt.Color;
import java.awt.Component;
import java.awt.Font;
import java.awt.Graphics;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.util.ArrayList;
import java.util.List;
import javax.swing.BorderFactory;
import javax.swing.DefaultCellEditor;
import javax.swing.Icon;
import javax.swing.JButton;
import javax.swing.JColorChooser;
import javax.swing.JComboBox;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JPopupMenu;
import javax.swing.JScrollPane;
import javax.swing.JTabbedPane;
import javax.swing.JTable;
import javax.swing.JTextField;
import javax.swing.ListSelectionModel;
import javax.swing.event.DocumentEvent;
import javax.swing.event.DocumentListener;
import javax.swing.table.AbstractTableModel;
import javax.swing.table.DefaultTableCellRenderer;
import javax.swing.table.TableCellEditor;
import javax.swing.table.TableCellRenderer;

/** Свойства и события элемента, выбранного в просмотре .xaml. */
public final class XamlProperties extends JPanel {
    /** Без {@code editor} — заголовок раздела. */
    private record Row(String name, String value, String shown, String editor, List<String> options, String doc,
                       boolean nested) {
        boolean isGroup() {
            return editor == null;
        }

        String text() {
            return nested ? "(задано тегом)" : value != null ? value : shown;
        }
    }

    private static final class Outer {
        final int offset;
        final String title;

        Outer(int offset, String title) {
            this.offset = offset;
            this.title = title;
        }

        @Override
        public String toString() {
            return title;
        }
    }

    private final XamlModel model;
    private final JComboBox<Outer> path = new JComboBox<>();
    private final JTextField filter = new JTextField();
    private final JLabel hint = new JLabel(" ");
    private final Table properties = new Table("Свойство", "Значение");
    private final Table events = new Table("Событие", "Метод");
    /** Выбор в списке меняет программа, а не пользователь. */
    private boolean filling;
    private int shownFor = -1;

    public XamlProperties(XamlModel model) {
        super(new BorderLayout());
        this.model = model;
        JPanel top = new JPanel(new BorderLayout(0, 4));
        top.setBorder(BorderFactory.createEmptyBorder(6, 6, 6, 6));
        path.setToolTipText("Выбранный элемент и всё, что его окружает");
        path.addActionListener(e -> {
            if (!filling && path.getSelectedItem() instanceof Outer outer) {
                model.select(outer.offset);
            }
        });
        filter.setToolTipText("Искать свойство по имени");
        filter.getDocument().addDocumentListener(new DocumentListener() {
            @Override
            public void insertUpdate(DocumentEvent e) {
                refresh();
            }

            @Override
            public void removeUpdate(DocumentEvent e) {
                refresh();
            }

            @Override
            public void changedUpdate(DocumentEvent e) {
            }
        });
        top.add(path, BorderLayout.NORTH);
        top.add(filter);
        JTabbedPane tabs = new JTabbedPane();
        tabs.addTab("Свойства", new JScrollPane(properties));
        tabs.addTab("События", new JScrollPane(events));
        hint.setBorder(BorderFactory.createEmptyBorder(6, 8, 6, 8));
        add(top, BorderLayout.NORTH);
        add(tabs);
        add(hint, BorderLayout.SOUTH);
        events.addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                // Двойной щелчок по имени события создаёт метод и открывает его.
                int row = events.rowAtPoint(e.getPoint());
                if (e.getClickCount() == 2 && row >= 0 && events.columnAtPoint(e.getPoint()) == 0) {
                    model.createHandler(model.selected(), events.rows.get(row).name());
                }
            }
        });
        model.listen(this::refresh);
        refresh();
    }

    private static String text(JsonObject o, String key) {
        JsonElement value = o.get(key);
        return value == null || value.isJsonNull() ? null : value.getAsString();
    }

    private void refresh() {
        // Начатую правку обновление не прерывает, если выбран всё тот же элемент.
        if ((properties.isEditing() || events.isEditing()) && shownFor == model.selected()) {
            return;
        }
        properties.stop();
        events.stop();
        shownFor = model.selected();
        JsonObject seen = model.inspected();
        filling = true;
        path.removeAllItems();
        List<Row> rows = new ArrayList<>();
        List<Row> found = new ArrayList<>();
        if (seen != null) {
            for (JsonElement p : seen.getAsJsonArray("path")) {
                JsonObject o = p.getAsJsonObject();
                path.addItem(new Outer(o.get("offset").getAsInt(), o.get("title").getAsString()));
            }
            path.setSelectedIndex(path.getItemCount() - 1);
            String wanted = filter.getText().trim().toLowerCase();
            String group = "";
            for (JsonElement r : seen.getAsJsonArray("rows")) {
                JsonObject o = r.getAsJsonObject();
                if (!text(o, "name").toLowerCase().contains(wanted)) {
                    continue;
                }
                if (!group.equals(text(o, "group"))) {
                    group = text(o, "group");
                    rows.add(new Row(group, null, "", null, List.of(), "", true));
                }
                List<String> options = new ArrayList<>();
                JsonArray given = o.getAsJsonArray("options");
                given.forEach(v -> options.add(v.getAsString()));
                rows.add(new Row(text(o, "name"), text(o, "value"), text(o, "shown"), text(o, "editor"), options,
                        text(o, "doc"), o.get("nested").getAsBoolean()));
            }
            for (JsonElement r : seen.getAsJsonArray("events")) {
                JsonObject o = r.getAsJsonObject();
                if (text(o, "name").toLowerCase().contains(wanted)) {
                    found.add(new Row(text(o, "name"), text(o, "value"), "", "text", List.of(),
                            text(o, "doc") + " Двойной щелчок по имени создаст метод.", false));
                }
            }
        }
        filling = false;
        properties.show(rows);
        events.show(found);
    }

    /** Пустое поле — свойство убирается из разметки. */
    private void set(Row row, String value) {
        String before = row.value() == null ? "" : row.value();
        if (value.equals(before) || row.value() == null && value.equals(row.shown())) {
            return;
        }
        model.setProperty(row.name(), value.isEmpty() ? null : value);
    }

    private static Color color(String text) {
        try {
            if (text == null || !text.startsWith("#")) {
                return null;
            }
            long v = Long.parseLong(text.substring(1), 16);
            return text.length() == 9 ? new Color((int) v, true) : text.length() == 7 ? new Color((int) v) : null;
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** Квадратик цвета рядом со значением кисти. */
    private record Swatch(Color color) implements Icon {
        @Override
        public void paintIcon(Component c, Graphics g, int x, int y) {
            g.setColor(color);
            g.fillRect(x, y, 12, 12);
            g.setColor(Color.GRAY);
            g.drawRect(x, y, 12, 12);
        }

        @Override
        public int getIconWidth() {
            return 14;
        }

        @Override
        public int getIconHeight() {
            return 13;
        }
    }

    private final class Table extends JTable {
        private List<Row> rows = new ArrayList<>();
        private final AbstractTableModel data;

        Table(String first, String second) {
            data = new AbstractTableModel() {
                @Override
                public int getRowCount() {
                    return rows.size();
                }

                @Override
                public int getColumnCount() {
                    return 2;
                }

                @Override
                public String getColumnName(int column) {
                    return column == 0 ? first : second;
                }

                @Override
                public Object getValueAt(int row, int column) {
                    Row r = rows.get(row);
                    return column == 0 ? r.name() : r.text();
                }

                @Override
                public boolean isCellEditable(int row, int column) {
                    return column == 1 && !rows.get(row).isGroup() && !rows.get(row).nested();
                }

                @Override
                public void setValueAt(Object value, int row, int column) {
                    set(rows.get(row), String.valueOf(value).trim());
                }
            };
            setModel(data);
            setRowHeight(24);
            setSelectionMode(ListSelectionModel.SINGLE_SELECTION);
            putClientProperty("terminateEditOnFocusLost", Boolean.TRUE);
            getTableHeader().setReorderingAllowed(false);
            getSelectionModel().addListSelectionListener(e -> {
                int row = getSelectedRow();
                if (row >= 0 && row < rows.size()) {
                    // HTML переносит длинное пояснение на следующую строку.
                    hint.setText("<html>" + rows.get(row).doc().replace("&", "&amp;").replace("<", "&lt;") + "</html>");
                }
            });
            addMouseListener(new MouseAdapter() {
                @Override
                public void mousePressed(MouseEvent e) {
                    menu(e);
                }

                @Override
                public void mouseReleased(MouseEvent e) {
                    menu(e);
                }
            });
        }

        void show(List<Row> next) {
            int kept = getSelectedRow();
            rows = next;
            data.fireTableDataChanged();
            if (kept >= 0 && kept < rows.size()) {
                setRowSelectionInterval(kept, kept);
            }
        }

        void stop() {
            if (isEditing()) {
                getCellEditor().cancelCellEditing();
            }
        }

        private void menu(MouseEvent e) {
            int at = rowAtPoint(e.getPoint());
            if (!e.isPopupTrigger() || at < 0 || rows.get(at).isGroup()) {
                return;
            }
            setRowSelectionInterval(at, at);
            Row row = rows.get(at);
            JPopupMenu popup = new JPopupMenu();
            var reset = popup.add("Сбросить");
            reset.setEnabled(row.value() != null && !row.nested());
            reset.addActionListener(a -> model.setProperty(row.name(), null));
            if ("brush".equals(row.editor()) && !row.nested()) {
                popup.add("Выбрать цвет…").addActionListener(a -> choose(row));
            }
            popup.show(this, e.getX(), e.getY());
        }

        private void choose(Row row) {
            Color picked = JColorChooser.showDialog(this, row.name(), color(row.text()));
            if (picked != null) {
                String hex = picked.getAlpha() == 255 ? String.format("#%06X", picked.getRGB() & 0xFFFFFF)
                        : String.format("#%08X", picked.getRGB());
                model.setProperty(row.name(), hex);
            }
        }

        @Override
        public TableCellRenderer getCellRenderer(int row, int column) {
            return new DefaultTableCellRenderer() {
                @Override
                public Component getTableCellRendererComponent(JTable table, Object value, boolean selected,
                                                               boolean focused, int row, int column) {
                    Row r = rows.get(row);
                    boolean group = r.isGroup();
                    super.getTableCellRendererComponent(table, group && column == 1 ? "" : value, selected && !group, false, row, column);
                    // Записанное в разметке — жирным, действующее само по себе — бледным.
                    boolean own = r.value() != null;
                    setFont(table.getFont().deriveFont(group || own && column == 1 ? Font.BOLD : Font.PLAIN));
                    if (column == 1 && !own && !selected) {
                        setForeground(Color.GRAY);
                    } else if (!selected) {
                        setForeground(table.getForeground());
                    }
                    Color c = column == 1 && "brush".equals(r.editor()) ? color(r.text()) : null;
                    setIcon(c == null ? null : new Swatch(c));
                    setToolTipText(r.doc().isEmpty() ? null : r.doc());
                    return this;
                }
            };
        }

        @Override
        public TableCellEditor getCellEditor(int row, int column) {
            Row r = rows.get(row);
            if (!r.options().isEmpty()) {
                // Вместо готового значения можно вписать привязку: {Binding Done}.
                JComboBox<String> box = new JComboBox<>(r.options().toArray(new String[0]));
                box.setEditable(true);
                return new DefaultCellEditor(box);
            }
            JTextField field = new JTextField();
            if ("brush".equals(r.editor())) {
                return new BrushEditor(field, r);
            }
            DefaultCellEditor editor = new DefaultCellEditor(field);
            editor.setClickCountToStart(1);
            return editor;
        }

        /** Поле с кнопкой выбора цвета. */
        private final class BrushEditor extends DefaultCellEditor {
            private final JPanel panel = new JPanel(new BorderLayout());

            BrushEditor(JTextField field, Row row) {
                super(field);
                setClickCountToStart(1);
                JButton more = new JButton("…");
                more.setFocusable(false);
                more.addActionListener(e -> {
                    cancelCellEditing();
                    choose(row);
                });
                panel.add(field);
                panel.add(more, BorderLayout.EAST);
            }

            @Override
            public Component getTableCellEditorComponent(JTable table, Object value, boolean selected, int row, int column) {
                super.getTableCellEditorComponent(table, value, selected, row, column);
                return panel;
            }
        }
    }
}
