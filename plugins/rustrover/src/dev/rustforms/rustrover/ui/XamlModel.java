package dev.rustforms.rustrover.ui;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import javax.imageio.ImageIO;

/** Просмотр одного файла .xaml: что спросить у программы просмотра и что показать. */
public final class XamlModel {
    /** Ошибка разметки; {@code own} — в этом файле, а не в подключённом. */
    public record Problem(String message, int start, int end, int line, boolean own) {
    }

    /** То, что меняется снаружи холста. */
    public interface Host {
        /** Картинка или ошибки обновились. */
        void updated();

        /** Щёлкнули по элементу: его тег начинается и кончается здесь. */
        void picked(int start, int end);

        /** Обработчик создан: дописать в разметку и открыть код. */
        void handler(Integer offset, String text, String file, int line);

        void failed(String message);

        /** Дизайнер меняет текст: правки идут с конца, затем курсор ставится на выбранный тег. */
        void edit(String name, List<Edit> edits, int select);
    }

    /** Замена куска текста. */
    public record Edit(int start, int end, String text) {
    }

    private final Session session;
    private final Host host;
    private final XamlCanvas canvas;
    private String text = "";
    private double zoom = 1;
    /** Точек экрана в единице Swing. */
    private double screen = 1;
    private Boolean dark;
    private List<Problem> problems = List.of();
    private List<String> warnings = List.of();
    private boolean waiting;
    private boolean again;
    private final List<Runnable> listeners = new ArrayList<>();
    private int selected = -1;
    private JsonObject inspected;
    private boolean picking;
    private String tool;
    private boolean tracking;
    private JsonObject next;
    private Map<Integer, double[]> others = new LinkedHashMap<>();

    public XamlModel(Session session, Host host) {
        this.session = session;
        this.host = host;
        canvas = new XamlCanvas(this);
    }

    public XamlCanvas canvas() {
        return canvas;
    }

    public List<Problem> problems() {
        return problems;
    }

    public List<String> warnings() {
        return warnings;
    }

    public double zoom() {
        return zoom;
    }

    public Boolean dark() {
        return dark;
    }

    public void setZoom(double value) {
        zoom = Math.max(0.25, Math.min(4, value));
        render();
    }

    /** {@code null} — тема системы. */
    public void setDark(Boolean value) {
        dark = value;
        render();
    }

    public void setScreenScale(double value) {
        screen = value;
    }

    public void setText(String value) {
        text = value;
        render();
    }

    private static JsonObject command(String op) {
        JsonObject request = new JsonObject();
        request.addProperty("op", op);
        return request;
    }

    /** Пока готовится кадр, новые запросы сливаются в один. */
    public void render() {
        if (waiting) {
            again = true;
            return;
        }
        waiting = true;
        JsonObject request = command("render");
        request.addProperty("text", text);
        request.addProperty("scale", zoom * screen);
        if (dark != null) {
            request.addProperty("dark", dark);
        }
        double shown = zoom;
        session.send(request, reply -> {
            waiting = false;
            rendered(reply, shown);
            if (again) {
                again = false;
                render();
            }
        });
    }

    private void rendered(JsonObject reply, double shown) {
        if (reply.has("error")) {
            canvas.setStale(true);
            host.failed(reply.get("error").getAsString());
            return;
        }
        List<Problem> found = new ArrayList<>();
        for (JsonElement element : reply.getAsJsonArray("errors")) {
            JsonObject e = element.getAsJsonObject();
            found.add(new Problem(e.get("message").getAsString(), e.get("start").getAsInt(), e.get("end").getAsInt(),
                    e.get("line").getAsInt(), e.get("own").getAsBoolean()));
        }
        problems = found;
        List<String> notes = new ArrayList<>();
        reply.getAsJsonArray("warnings").forEach(w -> notes.add(w.getAsString()));
        warnings = notes;
        if (reply.has("image")) {
            try {
                byte[] png = Base64.getDecoder().decode(reply.get("image").getAsString());
                BufferedImage image = ImageIO.read(new ByteArrayInputStream(png));
                canvas.show(image, reply.get("width").getAsDouble(), reply.get("height").getAsDouble(), shown);
                refreshOthers();
                // Свойства и границы Grid относятся к прежней картинке.
                inspected = null;
            } catch (IOException e) {
                host.failed("Картинка не прочитана: " + e.getMessage());
            }
        } else if (!found.isEmpty()) {
            canvas.setStale(true);
        }
        host.updated();
    }

    // ---- выбор ----

    /** Место тега выбранного элемента; −1 — ничего. */
    public int selected() {
        return selected;
    }

    /** Свойства и события выбранного; {@code null} — ничего не выбрано. */
    public JsonObject inspected() {
        return inspected;
    }

    boolean isRoot() {
        return inspected == null || inspected.get("root").getAsBoolean();
    }

    /** Картинка соответствует тексту, и его можно менять мышью. */
    boolean isReady() {
        return !waiting && problems.isEmpty() && canvas.hasImage();
    }

    public void listen(Runnable listener) {
        listeners.add(listener);
    }

    private void changed() {
        listeners.forEach(Runnable::run);
    }

    /** Элемент под мышью становится выбранным. */
    void pick(double x, double y, boolean twice, boolean add) {
        JsonObject request = command("find");
        request.addProperty("x", x);
        request.addProperty("y", y);
        picking = true;
        session.send(request, reply -> {
            picking = false;
            if (!reply.has("start")) {
                return;
            }
            if (add) {
                addToSelection(reply);
            }
            found(reply);
            host.picked(selected, reply.get("end").getAsInt());
            if (twice) {
                createHandler(selected, null);
            }
        });
    }

    /** Ctrl или Shift: прежний выбор остаётся, а повторный щелчок по элементу убирает его. */
    private void addToSelection(JsonObject reply) {
        int start = reply.get("start").getAsInt();
        if (start == selected || isRoot()) {
            return;
        }
        Map<Integer, double[]> kept = new LinkedHashMap<>(others);
        if (kept.remove(start) == null && selected >= 0 && canvas.selection() != null) {
            kept.put(selected, canvas.selection());
        }
        // Главным становится новый элемент; found() не должен сбросить остальных.
        selected = start;
        inspected = null;
        others = kept;
    }

    /** Остальные выбранные элементы: место тега и прямоугольник. */
    Map<Integer, double[]> others() {
        return others;
    }

    private void addOffsets(JsonObject action) {
        if (others.isEmpty()) {
            return;
        }
        JsonArray all = new JsonArray();
        others.keySet().forEach(all::add);
        all.add(selected);
        action.add("offsets", all);
    }

    /** Места остальных выбранных после правок. */
    private void shiftOthers(List<Edit> edits) {
        Map<Integer, double[]> moved = new LinkedHashMap<>();
        others.forEach((offset, bounds) -> {
            int at = offset;
            for (Edit e : edits) {
                if (e.end() <= offset) {
                    at += e.text().length() - (e.end() - e.start());
                }
            }
            moved.put(at, bounds);
        });
        others = moved;
    }

    /** Картинка новая: прямоугольники остальных выбранных могли измениться. */
    private void refreshOthers() {
        for (int offset : List.copyOf(others.keySet())) {
            JsonObject request = command("at");
            request.addProperty("offset", offset);
            session.send(request, reply -> {
                if (!others.containsKey(offset)) {
                    return;
                }
                if (reply.has("start") && reply.get("start").getAsInt() == offset) {
                    others.put(offset, bounds(reply));
                } else {
                    others.remove(offset);
                }
                canvas.repaint();
            });
        }
    }

    boolean isPicking() {
        return picking;
    }

    private void found(JsonObject reply) {
        int start = reply.has("start") ? reply.get("start").getAsInt() : -1;
        canvas.select(reply.has("bounds") ? bounds(reply) : null);
        if (start != selected) {
            selected = start;
            inspected = null;
            others = new LinkedHashMap<>();
        }
        if (start < 0) {
            changed();
            return;
        }
        JsonObject request = command("inspect");
        request.addProperty("offset", start);
        session.send(request, seen -> {
            if (start == selected) {
                inspected = seen.has("error") ? null : seen;
                changed();
                canvas.repaint();
            }
        });
    }

    /** Выбирает внешний элемент. */
    void selectOuter() {
        if (inspected == null) {
            return;
        }
        JsonArray path = inspected.getAsJsonArray("path");
        if (path.size() > 1) {
            select(path.get(path.size() - 2).getAsJsonObject().get("offset").getAsInt());
        }
    }

    public void select(int offset) {
        host.picked(offset, offset);
        caretMoved(offset);
    }

    // ---- дизайнер ----

    /** Элемент из Toolbox, который поставит следующий щелчок. */
    public String tool() {
        return tool;
    }

    public void setTool(String name) {
        tool = name;
        canvas.endDrag();
        changed();
    }

    /** Группы элементов для Toolbox. */
    public void toolbox(Consumer<JsonArray> reply) {
        session.send(command("toolbox"), answer -> {
            if (answer.has("groups")) {
                reply.accept(answer.getAsJsonArray("groups"));
            }
        });
    }

    static JsonObject action(String mode) {
        JsonObject action = new JsonObject();
        action.addProperty("mode", mode);
        return action;
    }

    private JsonObject onSelected(String mode) {
        JsonObject action = action(mode);
        action.addProperty("offset", selected);
        addOffsets(action);
        return action;
    }

    /** Спрашивает, что получится, если отпустить мышь здесь; спешащие запросы пропускаются. */
    void track(JsonObject action) {
        if (tracking) {
            next = action;
            return;
        }
        tracking = true;
        action.addProperty("op", "track");
        session.send(action, reply -> {
            tracking = false;
            canvas.showPlan(reply);
            if (next != null) {
                JsonObject last = next;
                next = null;
                track(last);
            }
        });
    }

    void forgetTracking() {
        next = null;
    }

    /** Выполняет действие: правки уходят в текст редактора. */
    void perform(JsonObject action, String name) {
        next = null;
        action.addProperty("op", "apply");
        action.addProperty("text", text);
        session.send(action, reply -> {
            canvas.showPlan(null);
            if (reply.has("error")) {
                host.failed(reply.get("error").getAsString());
                changed();
                return;
            }
            List<Edit> edits = new ArrayList<>();
            for (JsonElement element : reply.getAsJsonArray("edits")) {
                JsonObject e = element.getAsJsonObject();
                edits.add(new Edit(e.get("start").getAsInt(), e.get("end").getAsInt(), e.get("text").getAsString()));
            }
            // Правки с конца, чтобы места ещё не сделанных не съезжали.
            edits.sort((a, b) -> a.start() != b.start() ? b.start() - a.start() : b.end() - a.end());
            if (!edits.isEmpty()) {
                if ("delete".equals(action.get("mode").getAsString())) {
                    others = new LinkedHashMap<>();
                } else {
                    shiftOthers(edits);
                    selected = reply.get("select").getAsInt();
                }
                host.edit(name, edits, reply.get("select").getAsInt());
            }
        });
    }

    /** Ставит элемент из Toolbox внутрь выбранного или рядом с ним. */
    public void append(String type) {
        JsonObject action = action("insert");
        action.addProperty("type", type);
        action.addProperty("into", Math.max(selected, 0));
        setTool(null);
        if (selected >= 0) {
            perform(action, "Добавить " + type);
        }
    }

    public void delete() {
        if (selected >= 0 && isReady()) {
            perform(onSelected("delete"), "Удалить элемент");
        }
    }

    public void duplicate() {
        if (selected >= 0 && isReady()) {
            perform(onSelected("duplicate"), "Копия элемента");
        }
    }

    /** Выравнивает выбранные элементы по последнему: left, center, right, top, middle, bottom, width, height. */
    public void align(String how) {
        if (others.isEmpty()) {
            host.failed("Выберите несколько элементов: щелчок с Ctrl или Shift");
        } else if (isReady()) {
            JsonObject action = onSelected("align");
            action.addProperty("how", how);
            perform(action, "Выровнять элементы");
        }
    }

    /** Начало и длина строк и столбцов выбранного Grid; {@code null} — выбран не он. */
    double[][] lines(boolean columns) {
        if (inspected == null || !inspected.has("lines") || inspected.get("lines").isJsonNull()) {
            return null;
        }
        JsonArray all = inspected.getAsJsonObject("lines").getAsJsonArray(columns ? "columns" : "rows");
        double[][] out = new double[all.size()][2];
        for (int i = 0; i < out.length; i++) {
            JsonArray line = all.get(i).getAsJsonArray();
            out[i] = new double[] {line.get(0).getAsDouble(), line.get(1).getAsDouble()};
        }
        return out;
    }

    JsonObject lineAction(String mode, boolean columns, int index) {
        JsonObject action = action(mode);
        action.addProperty("offset", selected);
        action.addProperty("columns", columns);
        action.addProperty("index", index);
        return action;
    }

    /** Сдвигает выбранный элемент стрелками. */
    void nudge(int dx, int dy) {
        double[] at = canvas.selection();
        if (at == null || isRoot() || !isReady()) {
            return;
        }
        JsonObject action = onSelected("move");
        action.addProperty("dx", dx);
        action.addProperty("dy", dy);
        action.addProperty("x", at[0] + dx);
        action.addProperty("y", at[1] + dy);
        action.addProperty("px", at[0] + at[2] / 2);
        action.addProperty("py", at[1] + at[3] / 2);
        perform(action, "Сдвинуть элемент");
    }

    /** Меняет свойство; {@code null} — убрать из разметки. */
    public void setProperty(String name, String value) {
        if (selected < 0) {
            return;
        }
        JsonObject action = onSelected("set");
        action.addProperty("name", name);
        if (value != null) {
            action.addProperty("value", value);
        }
        perform(action, "Свойство " + name);
    }

    private static double[] bounds(JsonObject reply) {
        JsonArray array = reply.getAsJsonArray("bounds");
        double[] out = new double[4];
        for (int i = 0; i < 4; i++) {
            out[i] = array.get(i).getAsDouble();
        }
        return out;
    }

    /** Создаёт обработчик события для тега в этом месте; {@code null} — главного события. */
    public void createHandler(int offset, String event) {
        JsonObject request = command("handler");
        request.addProperty("text", text);
        request.addProperty("offset", offset);
        if (event != null) {
            request.addProperty("event", event);
        }
        session.send(request, reply -> {
            if (reply.has("error")) {
                host.failed(reply.get("error").getAsString());
                return;
            }
            JsonElement insert = reply.get("insert");
            Integer at = null;
            String added = null;
            if (!insert.isJsonNull()) {
                at = insert.getAsJsonObject().get("offset").getAsInt();
                added = insert.getAsJsonObject().get("text").getAsString();
            }
            host.handler(at, added, reply.get("file").getAsString(), reply.get("line").getAsInt());
        });
    }

    /** Обводит элемент, внутри тега которого стоит курсор. */
    public void caretMoved(int offset) {
        // Ошибка в тексте — места уже не совпадают с картинкой.
        if (!problems.isEmpty() || canvas.isDragging()) {
            return;
        }
        JsonObject request = command("at");
        request.addProperty("offset", offset);
        session.send(request, this::found);
    }

    /** Подсказки для места в тексте; ответ — не в потоке интерфейса. */
    public void complete(String current, int offset, Consumer<JsonObject> reply) {
        JsonObject request = command("complete");
        request.addProperty("text", current);
        request.addProperty("offset", offset);
        session.ask(request, reply);
    }
}
