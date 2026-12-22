package dev.rustforms.rustrover.ui;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Cursor;
import java.awt.Dimension;
import java.awt.FontMetrics;
import java.awt.Graphics;
import java.awt.Graphics2D;
import java.awt.Point;
import java.awt.RenderingHints;
import java.awt.datatransfer.DataFlavor;
import java.awt.event.ActionEvent;
import java.awt.event.InputEvent;
import java.awt.event.KeyEvent;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.event.MouseWheelEvent;
import java.awt.image.BufferedImage;
import javax.swing.AbstractAction;
import javax.swing.JComponent;
import javax.swing.KeyStroke;
import javax.swing.SwingUtilities;
import javax.swing.TransferHandler;

/** Картинка окна RustXaml: выбор, перетаскивание и размеры мышью. */
public final class XamlCanvas extends JComponent {
    static final String DRAG_PREFIX = "rustxaml:";

    private static final int GAP = 24;
    /** Сторона квадратика на рамке и ручки, за которую элемент носят. */
    private static final int HANDLE = 7;
    private static final int GRIP = 16;
    private static final int SNAP = 6;
    /** Ширина полоски у края Grid, щелчок по которой делит его. */
    private static final int RULER = 11;
    private static final Color ACCENT = new Color(0x3574F0);
    private static final Color GUIDE = new Color(0xE0409A);

    private enum Drag { NONE, PRESSED, MOVE, SIZE, LINE }

    /** Граница Grid: столбцов ли она и после какого стоит; −1 — новая граница в точке {@code at}. */
    private record GridLine(boolean columns, int index, double at) {
    }

    private final XamlModel model;
    private BufferedImage image;
    private double width;
    private double height;
    private double zoom = 1;
    private double[] selection;
    /** Разметка с ошибкой: показана прошлая картинка. */
    private boolean stale;

    private Drag drag = Drag.NONE;
    private Point pressed;
    private Point last;
    /** Какой край тянут: −1, 0 или 1 по каждой оси. */
    private int[] edges = {0, 0};
    private double[] origin;
    private JsonObject plan;
    private GridLine line;
    /** Над холстом держат элемент из Toolbox. */
    private boolean dropping;

    XamlCanvas(XamlModel model) {
        this.model = model;
        setFocusable(true);
        setFocusTraversalKeysEnabled(false);
        MouseAdapter mouse = new MouseAdapter() {
            @Override
            public void mousePressed(MouseEvent e) {
                press(e);
            }

            @Override
            public void mouseDragged(MouseEvent e) {
                drag(e);
            }

            @Override
            public void mouseReleased(MouseEvent e) {
                release(e);
            }

            @Override
            public void mouseMoved(MouseEvent e) {
                last = e.getPoint();
                if (dropping) {
                    // Мышь снова обычная: перетаскивание из Toolbox отменили.
                    dropping = false;
                    showPlan(null);
                }
                if (model.tool() != null && image != null) {
                    setCursor(Cursor.getPredefinedCursor(Cursor.CROSSHAIR_CURSOR));
                    model.track(insert(model.tool(), e.getPoint(), e.isAltDown()));
                } else {
                    GridLine before = line;
                    line = handleAt(last) != null || onGrip(last) ? null : lineAt(last);
                    if (before != line) {
                        repaint();
                    }
                    setCursor(Cursor.getPredefinedCursor(cursorAt(e.getPoint())));
                }
            }

            @Override
            public void mouseExited(MouseEvent e) {
                if (drag == Drag.NONE) {
                    model.forgetTracking();
                    showPlan(null);
                }
            }

            @Override
            public void mouseWheelMoved(MouseWheelEvent e) {
                if (e.isControlDown()) {
                    model.setZoom(model.zoom() * (e.getPreciseWheelRotation() < 0 ? 1.1 : 1 / 1.1));
                } else if (getParent() != null) {
                    // Без Ctrl колесо прокручивает саму область.
                    getParent().dispatchEvent(SwingUtilities.convertMouseEvent(XamlCanvas.this, e, getParent()));
                }
            }
        };
        addMouseListener(mouse);
        addMouseMotionListener(mouse);
        addMouseWheelListener(mouse);
        int menu = java.awt.GraphicsEnvironment.isHeadless() ? InputEvent.CTRL_DOWN_MASK : getToolkit().getMenuShortcutKeyMaskEx();
        key(KeyEvent.VK_DELETE, 0, model::delete);
        key(KeyEvent.VK_D, menu, model::duplicate);
        key(KeyEvent.VK_ESCAPE, 0, this::escape);
        int[][] arrows = {{KeyEvent.VK_LEFT, -1, 0}, {KeyEvent.VK_RIGHT, 1, 0}, {KeyEvent.VK_UP, 0, -1}, {KeyEvent.VK_DOWN, 0, 1}};
        for (int[] a : arrows) {
            key(a[0], 0, () -> model.nudge(a[1], a[2]));
            key(a[0], InputEvent.SHIFT_DOWN_MASK, () -> model.nudge(a[1] * 10, a[2] * 10));
        }
        setTransferHandler(new TransferHandler() {
            @Override
            public boolean canImport(TransferSupport support) {
                String type = type(support);
                if (type == null || image == null || !support.isDrop()) {
                    return false;
                }
                dropping = true;
                last = support.getDropLocation().getDropPoint();
                model.track(insert(type, support.getDropLocation().getDropPoint(), false));
                return true;
            }

            @Override
            public boolean importData(TransferSupport support) {
                String type = type(support);
                if (type == null) {
                    return false;
                }
                dropping = false;
                model.perform(insert(type, support.getDropLocation().getDropPoint(), false), "Добавить " + type);
                model.setTool(null);
                requestFocusInWindow();
                return true;
            }

            private String type(TransferSupport support) {
                try {
                    if (!support.isDataFlavorSupported(DataFlavor.stringFlavor)) {
                        return null;
                    }
                    String text = (String) support.getTransferable().getTransferData(DataFlavor.stringFlavor);
                    return text.startsWith(DRAG_PREFIX) ? text.substring(DRAG_PREFIX.length()) : null;
                } catch (java.io.IOException | java.awt.datatransfer.UnsupportedFlavorException e) {
                    return null;
                }
            }
        });
    }

    private void key(int code, int modifiers, Runnable run) {
        String name = code + ":" + modifiers;
        getInputMap().put(KeyStroke.getKeyStroke(code, modifiers), name);
        getActionMap().put(name, new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                run.run();
            }
        });
    }

    private void escape() {
        if (drag != Drag.NONE) {
            endDrag();
        } else if (model.tool() != null) {
            model.setTool(null);
        } else {
            model.selectOuter();
        }
    }

    // ---- мышь ----

    private double logical(int screen) {
        return (screen - GAP) / zoom;
    }

    private int screen(double logical) {
        return GAP + (int) Math.round(logical * zoom);
    }

    private JsonObject at(String mode, Point p, boolean free) {
        JsonObject action = XamlModel.action(mode);
        action.addProperty("px", logical(p.x));
        action.addProperty("py", logical(p.y));
        // Alt отключает прилипание.
        action.addProperty("snap", free ? 0 : SNAP / zoom);
        return action;
    }

    private JsonObject insert(String type, Point p, boolean free) {
        JsonObject action = at("insert", p, free);
        action.addProperty("type", type);
        return action;
    }

    /** Край рамки под мышью: {ось x, ось y}; {@code null} — не на рамке. */
    private int[] handleAt(Point p) {
        if (selection == null || !model.isReady()) {
            return null;
        }
        int[] r = {screen(selection[0]), screen(selection[1]), screen(selection[0] + selection[2]), screen(selection[1] + selection[3])};
        for (int[] h : handles()) {
            int x = h[0] < 0 ? r[0] : h[0] > 0 ? r[2] : (r[0] + r[2]) / 2;
            int y = h[1] < 0 ? r[1] : h[1] > 0 ? r[3] : (r[1] + r[3]) / 2;
            if (Math.abs(p.x - x) <= HANDLE && Math.abs(p.y - y) <= HANDLE) {
                return h;
            }
        }
        return null;
    }

    /** У окна двигаются только правый и нижний края. */
    private int[][] handles() {
        return model.isRoot() ? new int[][] {{1, 0}, {0, 1}, {1, 1}}
                : new int[][] {{-1, -1}, {1, -1}, {-1, 1}, {1, 1}, {0, -1}, {-1, 0}, {1, 0}, {0, 1}};
    }

    private boolean onGrip(Point p) {
        if (selection == null || model.isRoot() || !model.isReady()) {
            return false;
        }
        int x = screen(selection[0]);
        int y = screen(selection[1]) - GRIP - 4;
        return p.x >= x && p.x < x + GRIP && p.y >= y && p.y < y + GRIP;
    }

    /** Граница выбранного Grid под мышью или место новой — на полоске вдоль верхнего и левого края. */
    private GridLine lineAt(Point p) {
        if (selection == null || !model.isReady() || !model.others().isEmpty()) {
            return null;
        }
        int[] r = {screen(selection[0]), screen(selection[1]), screen(selection[0] + selection[2]), screen(selection[1] + selection[3])};
        for (boolean columns : new boolean[] {true, false}) {
            double[][] lines = model.lines(columns);
            if (lines == null) {
                return null;
            }
            int along = columns ? p.x : p.y;
            int across = columns ? p.y : p.x;
            int from = columns ? r[1] : r[0];
            int to = columns ? r[3] : r[2];
            for (int i = 0; i + 1 < lines.length; i++) {
                double edge = (lines[i][0] + lines[i][1] + lines[i + 1][0]) / 2;
                if (across >= from - RULER && across <= to && Math.abs(along - screen(edge)) <= 4) {
                    return new GridLine(columns, i, edge);
                }
            }
            int start = columns ? r[0] + (model.isRoot() ? 0 : GRIP + 4) : r[1];
            int end = columns ? r[2] : r[3];
            if (across >= from - RULER && across < from - 2 && along > start && along < end) {
                return new GridLine(columns, -1, logical(along));
            }
        }
        return null;
    }

    private int cursorAt(Point p) {
        int[] h = handleAt(p);
        if (h != null) {
            if (h[0] == 0) {
                return h[1] < 0 ? Cursor.N_RESIZE_CURSOR : Cursor.S_RESIZE_CURSOR;
            }
            if (h[1] == 0) {
                return h[0] < 0 ? Cursor.W_RESIZE_CURSOR : Cursor.E_RESIZE_CURSOR;
            }
            return h[0] == h[1] ? Cursor.NW_RESIZE_CURSOR : Cursor.NE_RESIZE_CURSOR;
        }
        if (onGrip(p)) {
            return Cursor.MOVE_CURSOR;
        }
        if (line == null) {
            return Cursor.DEFAULT_CURSOR;
        }
        return line.index() < 0 ? Cursor.CROSSHAIR_CURSOR : line.columns() ? Cursor.E_RESIZE_CURSOR : Cursor.S_RESIZE_CURSOR;
    }

    private void press(MouseEvent e) {
        requestFocusInWindow();
        if (image == null) {
            return;
        }
        if (e.getButton() != MouseEvent.BUTTON1) {
            endDrag();
            if (model.tool() != null) {
                model.setTool(null);
            }
            return;
        }
        if (model.tool() != null) {
            String type = model.tool();
            JsonObject action = insert(type, e.getPoint(), e.isAltDown());
            model.setTool(null);
            model.perform(action, "Добавить " + type);
            return;
        }
        pressed = e.getPoint();
        int[] handle = handleAt(pressed);
        if (handle != null) {
            drag = Drag.SIZE;
            edges = handle;
            origin = selection.clone();
            return;
        }
        if (onGrip(pressed)) {
            drag = Drag.PRESSED;
            origin = selection.clone();
            return;
        }
        line = lineAt(pressed);
        if (line != null) {
            if (line.index() < 0) {
                JsonObject action = model.lineAction("addline", line.columns(), 0);
                action.addProperty("at", line.at());
                model.perform(action, line.columns() ? "Новый столбец" : "Новая строка");
            } else if (e.getClickCount() == 2) {
                drag = Drag.NONE;
                model.perform(model.lineAction("dropline", line.columns(), line.index()), "Убрать границу");
            } else {
                drag = Drag.LINE;
            }
            return;
        }
        double x = logical(pressed.x);
        double y = logical(pressed.y);
        if (x >= 0 && y >= 0 && x < width && y < height) {
            drag = Drag.PRESSED;
            origin = null;
            model.pick(x, y, e.getClickCount() == 2, e.isControlDown() || e.isShiftDown() || e.isMetaDown());
        }
    }

    private void drag(MouseEvent e) {
        last = e.getPoint();
        if (drag == Drag.PRESSED && last.distance(pressed) > 4 && !model.isPicking() && !model.isRoot()
                && selection != null && model.isReady()) {
            drag = Drag.MOVE;
            origin = origin == null ? selection.clone() : origin;
        }
        JsonObject action = dragged(e.isAltDown());
        if (action != null) {
            setCursor(Cursor.getPredefinedCursor(drag == Drag.MOVE ? Cursor.MOVE_CURSOR : cursorAt(pressed)));
            model.track(action);
        }
    }

    /** Что означает нынешнее положение мыши. */
    private JsonObject dragged(boolean free) {
        double dx = (last.x - pressed.x) / zoom;
        double dy = (last.y - pressed.y) / zoom;
        if (drag == Drag.LINE) {
            JsonObject action = model.lineAction("line", line.columns(), line.index());
            action.addProperty("by", line.columns() ? dx : dy);
            return action;
        }
        if (drag != Drag.MOVE && drag != Drag.SIZE) {
            return null;
        }
        JsonObject action = at(drag == Drag.MOVE ? "move" : "resize", last, free);
        action.addProperty("offset", model.selected());
        if (drag == Drag.MOVE) {
            if (!model.others().isEmpty()) {
                JsonArray all = new JsonArray();
                model.others().keySet().forEach(all::add);
                all.add(model.selected());
                action.add("offsets", all);
                action.addProperty("dx", dx);
                action.addProperty("dy", dy);
            }
            action.addProperty("x", origin[0] + dx);
            action.addProperty("y", origin[1] + dy);
            return action;
        }
        double[] r = origin.clone();
        double[] by = {dx, dy};
        for (int axis = 0; axis < 2; axis++) {
            if (edges[axis] < 0) {
                r[axis] += by[axis];
                r[axis + 2] -= by[axis];
            } else if (edges[axis] > 0) {
                r[axis + 2] += by[axis];
            }
        }
        action.addProperty("x", r[0]);
        action.addProperty("y", r[1]);
        action.addProperty("w", r[2]);
        action.addProperty("h", r[3]);
        action.addProperty("ex", edges[0]);
        action.addProperty("ey", edges[1]);
        return action;
    }

    private void release(MouseEvent e) {
        if (e.getButton() != MouseEvent.BUTTON1) {
            return;
        }
        last = e.getPoint();
        JsonObject action = pressed != null && last.distance(pressed) > 2 ? dragged(e.isAltDown()) : null;
        String name = drag == Drag.MOVE ? "Переместить элемент" : drag == Drag.LINE ? "Граница Grid" : "Размер элемента";
        drag = Drag.NONE;
        if (action != null) {
            model.perform(action, name);
        } else {
            endDrag();
        }
    }

    boolean isDragging() {
        return drag == Drag.MOVE || drag == Drag.SIZE || drag == Drag.LINE;
    }

    /** Отменяет перетаскивание. */
    void endDrag() {
        drag = Drag.NONE;
        model.forgetTracking();
        showPlan(null);
    }

    /** Показывает, куда встанет элемент; {@code null} — убрать. */
    void showPlan(JsonObject value) {
        // Ответ мог опоздать: мышь уже отпустили.
        plan = drag != Drag.NONE || model.tool() != null || dropping ? value : null;
        repaint();
    }

    // ---- вид ----

    /** Новая картинка; размеры — логические. */
    public void show(BufferedImage picture, double logicalWidth, double logicalHeight, double scale) {
        image = picture;
        width = logicalWidth;
        height = logicalHeight;
        zoom = scale;
        stale = false;
        revalidate();
        repaint();
    }

    public void setStale(boolean value) {
        if (stale != value) {
            stale = value;
            repaint();
        }
    }

    /** Рамка: x, y, ширина, высота; {@code null} — убрать. */
    public void select(double[] bounds) {
        selection = bounds;
        repaint();
    }

    public double[] selection() {
        return selection;
    }

    public boolean hasImage() {
        return image != null;
    }

    @Override
    public Dimension getPreferredSize() {
        return new Dimension((int) Math.ceil(width * zoom) + GAP * 2, (int) Math.ceil(height * zoom) + GAP * 2);
    }

    private static double[] numbers(JsonElement element) {
        JsonArray array = element.getAsJsonArray();
        double[] out = new double[4];
        for (int i = 0; i < 4; i++) {
            out[i] = array.get(i).getAsDouble();
        }
        return out;
    }

    private void frame(Graphics2D g, double[] r) {
        g.drawRect(screen(r[0]), screen(r[1]), screen(r[0] + r[2]) - screen(r[0]), screen(r[1] + r[3]) - screen(r[1]));
    }

    private void line(Graphics2D g, double[] r) {
        g.drawLine(screen(r[0]), screen(r[1]), screen(r[0] + r[2]), screen(r[1] + r[3]));
    }

    @Override
    protected void paintComponent(Graphics graphics) {
        if (image == null) {
            return;
        }
        Graphics2D g = (Graphics2D) graphics.create();
        int w = (int) Math.round(width * zoom);
        int h = (int) Math.round(height * zoom);
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR);
        g.drawImage(image, GAP, GAP, w, h, null);
        g.setColor(new Color(128, 128, 128, 110));
        g.drawRect(GAP - 1, GAP - 1, w + 1, h + 1);
        if (stale) {
            g.setColor(new Color(128, 128, 128, 70));
            g.fillRect(GAP, GAP, w, h);
        }
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        if (selection != null) {
            g.setColor(ACCENT);
            g.setStroke(new BasicStroke(1.5f));
            for (double[] other : model.others().values()) {
                frame(g, other);
            }
            frame(g, selection);
            paintLines(g);
            if (!isDragging() && model.isReady()) {
                paintHandles(g);
            }
        }
        if (plan != null) {
            paintPlan(g);
        }
        g.dispose();
    }

    /** Границы выбранного Grid и полоски, на которых их добавляют. */
    private void paintLines(Graphics2D g) {
        if (isDragging() && drag != Drag.LINE || !model.others().isEmpty()) {
            return;
        }
        int[] r = {screen(selection[0]), screen(selection[1]), screen(selection[0] + selection[2]), screen(selection[1] + selection[3])};
        for (boolean columns : new boolean[] {true, false}) {
            double[][] lines = model.lines(columns);
            if (lines == null) {
                return;
            }
            g.setColor(new Color(0x35, 0x74, 0xF0, 60));
            if (columns) {
                g.fillRect(r[0], r[1] - RULER, r[2] - r[0], RULER - 3);
            } else {
                g.fillRect(r[0] - RULER, r[1], RULER - 3, r[3] - r[1]);
            }
            g.setStroke(new BasicStroke(1, BasicStroke.CAP_BUTT, BasicStroke.JOIN_MITER, 4, new float[] {4, 3}, 0));
            g.setColor(ACCENT);
            for (int i = 0; i + 1 < lines.length; i++) {
                paintLine(g, r, columns, screen((lines[i][0] + lines[i][1] + lines[i + 1][0]) / 2));
            }
        }
        if (line != null && drag != Drag.LINE) {
            g.setStroke(new BasicStroke(2));
            g.setColor(line.index() < 0 ? GUIDE : ACCENT);
            paintLine(g, r, line.columns(), screen(line.at()));
        }
        g.setStroke(new BasicStroke(1.5f));
    }

    private void paintLine(Graphics2D g, int[] r, boolean columns, int at) {
        if (columns) {
            g.drawLine(at, r[1] - RULER, at, r[3]);
        } else {
            g.drawLine(r[0] - RULER, at, r[2], at);
        }
    }

    private void paintHandles(Graphics2D g) {
        int[] r = {screen(selection[0]), screen(selection[1]), screen(selection[0] + selection[2]), screen(selection[1] + selection[3])};
        g.setStroke(new BasicStroke(1));
        for (int[] at : handles()) {
            int x = at[0] < 0 ? r[0] : at[0] > 0 ? r[2] : (r[0] + r[2]) / 2;
            int y = at[1] < 0 ? r[1] : at[1] > 0 ? r[3] : (r[1] + r[3]) / 2;
            g.setColor(Color.WHITE);
            g.fillRect(x - HANDLE / 2, y - HANDLE / 2, HANDLE - 1, HANDLE - 1);
            g.setColor(ACCENT);
            g.drawRect(x - HANDLE / 2, y - HANDLE / 2, HANDLE - 1, HANDLE - 1);
        }
        if (!model.isRoot()) {
            int x = r[0];
            int y = r[1] - GRIP - 4;
            g.setColor(ACCENT);
            g.fillRoundRect(x, y, GRIP, GRIP, 4, 4);
            g.setColor(Color.WHITE);
            int c = GRIP / 2;
            g.drawLine(x + 3, y + c, x + GRIP - 4, y + c);
            g.drawLine(x + c, y + 3, x + c, y + GRIP - 4);
            int[][] tips = {{3, c, 1, 1}, {GRIP - 4, c, -1, 1}, {c, 3, 1, 1}, {c, GRIP - 4, 1, -1}};
            for (int i = 0; i < 4; i++) {
                int[] t = tips[i];
                int a = i < 2 ? t[2] * 2 : -2;
                int b = i < 2 ? -2 : t[3] * 2;
                int c2 = i < 2 ? t[2] * 2 : 2;
                int d = i < 2 ? 2 : t[3] * 2;
                g.drawLine(x + t[0], y + t[1], x + t[0] + a, y + t[1] + b);
                g.drawLine(x + t[0], y + t[1], x + t[0] + c2, y + t[1] + d);
            }
        }
    }

    private void paintPlan(Graphics2D g) {
        String label;
        if (plan.has("error")) {
            label = plan.get("error").getAsString();
        } else {
            label = plan.get("label").getAsString();
            double[] container = numbers(plan.get("container"));
            g.setColor(new Color(0x35, 0x74, 0xF0, 26));
            g.fillRect(screen(container[0]), screen(container[1]), screen(container[0] + container[2]) - screen(container[0]),
                    screen(container[1] + container[3]) - screen(container[1]));
            g.setColor(ACCENT);
            JsonElement mark = plan.get("line");
            if (mark != null && !mark.isJsonNull()) {
                g.setStroke(new BasicStroke(3));
                line(g, numbers(mark));
            } else {
                g.setStroke(new BasicStroke(1.5f, BasicStroke.CAP_BUTT, BasicStroke.JOIN_MITER, 4, new float[] {5, 4}, 0));
                frame(g, numbers(plan.get("ghost")));
            }
            g.setColor(GUIDE);
            g.setStroke(new BasicStroke(1));
            for (JsonElement guide : plan.getAsJsonArray("guides")) {
                line(g, numbers(guide));
            }
        }
        if (last != null && !label.isEmpty()) {
            FontMetrics m = g.getFontMetrics();
            int x = last.x + 14;
            int y = last.y + 18;
            g.setColor(new Color(0x2B2D30));
            g.fillRoundRect(x, y, m.stringWidth(label) + 14, m.getHeight() + 6, 6, 6);
            g.setColor(plan.has("error") ? new Color(0xF2A1A1) : Color.WHITE);
            g.drawString(label, x + 7, y + 3 + m.getAscent());
        }
    }
}
