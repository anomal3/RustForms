package dev.rustforms.rustrover.ui;

import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Dimension;
import java.awt.Graphics;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.event.MouseWheelEvent;
import java.awt.image.BufferedImage;
import javax.swing.JComponent;

/** Картинка окна RustXaml с рамкой вокруг выбранного элемента. */
public final class XamlCanvas extends JComponent {
    /** Действия мыши; координаты — в логических точках окна. */
    public interface Listener {
        void clicked(double x, double y, boolean twice);

        void zoomed(double factor);
    }

    private static final int GAP = 24;
    private static final Color ACCENT = new Color(0x3574F0);

    private BufferedImage image;
    private double width;
    private double height;
    private double zoom = 1;
    private double[] selection;
    /** Разметка с ошибкой: показана прошлая картинка. */
    private boolean stale;

    public XamlCanvas(Listener listener) {
        setFocusable(true);
        MouseAdapter mouse = new MouseAdapter() {
            @Override
            public void mousePressed(MouseEvent e) {
                requestFocusInWindow();
                double x = (e.getX() - GAP) / zoom;
                double y = (e.getY() - GAP) / zoom;
                if (image != null && e.getButton() == MouseEvent.BUTTON1 && x >= 0 && y >= 0 && x < width && y < height) {
                    listener.clicked(x, y, e.getClickCount() == 2);
                }
            }

            @Override
            public void mouseWheelMoved(MouseWheelEvent e) {
                if (e.isControlDown()) {
                    listener.zoomed(e.getPreciseWheelRotation() < 0 ? 1.1 : 1 / 1.1);
                } else if (getParent() != null) {
                    // Без Ctrl колесо прокручивает саму область.
                    getParent().dispatchEvent(javax.swing.SwingUtilities.convertMouseEvent(XamlCanvas.this, e, getParent()));
                }
            }
        };
        addMouseListener(mouse);
        addMouseWheelListener(mouse);
    }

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
        if (selection != null) {
            g.setColor(ACCENT);
            g.setStroke(new BasicStroke(1.5f));
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g.drawRect(GAP + (int) Math.round(selection[0] * zoom), GAP + (int) Math.round(selection[1] * zoom),
                    (int) Math.round(selection[2] * zoom), (int) Math.round(selection[3] * zoom));
        }
        g.dispose();
    }
}
