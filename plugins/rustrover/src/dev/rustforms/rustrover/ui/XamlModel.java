package dev.rustforms.rustrover.ui;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;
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

    public XamlModel(Session session, Host host) {
        this.session = session;
        this.host = host;
        canvas = new XamlCanvas(new XamlCanvas.Listener() {
            @Override
            public void clicked(double x, double y, boolean twice) {
                XamlModel.this.clicked(x, y, twice);
            }

            @Override
            public void zoomed(double factor) {
                setZoom(zoom * factor);
            }
        });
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
            } catch (IOException e) {
                host.failed("Картинка не прочитана: " + e.getMessage());
            }
        } else if (!found.isEmpty()) {
            canvas.setStale(true);
        }
        host.updated();
    }

    private void clicked(double x, double y, boolean twice) {
        JsonObject request = command("find");
        request.addProperty("x", x);
        request.addProperty("y", y);
        session.send(request, reply -> {
            if (!reply.has("start")) {
                return;
            }
            canvas.select(bounds(reply));
            int start = reply.get("start").getAsInt();
            host.picked(start, reply.get("end").getAsInt());
            if (twice) {
                createHandler(start);
            }
        });
    }

    private static double[] bounds(JsonObject reply) {
        JsonArray array = reply.getAsJsonArray("bounds");
        double[] out = new double[4];
        for (int i = 0; i < 4; i++) {
            out[i] = array.get(i).getAsDouble();
        }
        return out;
    }

    /** Создаёт обработчик события для тега в этом месте. */
    public void createHandler(int offset) {
        JsonObject request = command("handler");
        request.addProperty("text", text);
        request.addProperty("offset", offset);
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
        if (!problems.isEmpty()) {
            return;
        }
        JsonObject request = command("at");
        request.addProperty("offset", offset);
        session.send(request, reply -> canvas.select(reply.has("bounds") ? bounds(reply) : null));
    }

    /** Подсказки для места в тексте; ответ — не в потоке интерфейса. */
    public void complete(String current, int offset, Consumer<JsonObject> reply) {
        JsonObject request = command("complete");
        request.addProperty("text", current);
        request.addProperty("offset", offset);
        session.ask(request, reply);
    }
}
