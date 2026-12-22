package dev.rustforms.rustrover;

import com.intellij.icons.AllIcons;
import com.intellij.codeInsight.daemon.DaemonCodeAnalyzer;
import com.intellij.openapi.actionSystem.ActionManager;
import com.intellij.openapi.actionSystem.ActionToolbar;
import com.intellij.openapi.actionSystem.ActionUpdateThread;
import com.intellij.openapi.actionSystem.AnActionEvent;
import com.intellij.openapi.actionSystem.DefaultActionGroup;
import com.intellij.openapi.application.ApplicationManager;
import com.intellij.openapi.command.WriteCommandAction;
import com.intellij.openapi.editor.Document;
import com.intellij.openapi.editor.Editor;
import com.intellij.openapi.editor.ScrollType;
import com.intellij.openapi.editor.event.CaretEvent;
import com.intellij.openapi.editor.event.CaretListener;
import com.intellij.openapi.editor.event.DocumentEvent;
import com.intellij.openapi.editor.event.DocumentListener;
import com.intellij.openapi.fileEditor.FileDocumentManager;
import com.intellij.openapi.fileEditor.FileEditor;
import com.intellij.openapi.fileEditor.FileEditorState;
import com.intellij.openapi.fileEditor.TextEditor;
import com.intellij.openapi.project.DumbAwareAction;
import com.intellij.openapi.project.DumbAwareToggleAction;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.util.Key;
import com.intellij.openapi.util.UserDataHolderBase;
import com.intellij.openapi.vfs.VirtualFile;
import com.intellij.psi.PsiDocumentManager;
import com.intellij.psi.PsiFile;
import com.intellij.ui.components.JBScrollPane;
import com.intellij.ui.scale.JBUIScale;
import dev.rustforms.rustrover.ui.Session;
import dev.rustforms.rustrover.ui.XamlModel;
import dev.rustforms.rustrover.ui.XamlProperties;
import dev.rustforms.rustrover.ui.XamlToolbox;
import java.awt.BorderLayout;
import java.beans.PropertyChangeListener;
import java.io.IOException;
import java.nio.file.Path;
import java.util.List;
import javax.swing.BorderFactory;
import javax.swing.Icon;
import javax.swing.JComponent;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.Timer;
import org.jetbrains.annotations.NotNull;

/** Правая половина редактора .xaml: живая картинка окна. */
final class XamlEditor extends UserDataHolderBase implements FileEditor, XamlModel.Host {
    /** Просмотр открытого файла — отсюда берут данные подсказки и подчёркивание ошибок. */
    static final Key<XamlModel> MODEL = Key.create("rustxaml.model");

    private final Project project;
    private final VirtualFile file;
    private final TextEditor text;
    private final JPanel root = new JPanel(new BorderLayout());
    private final JLabel status = new JLabel(" ");
    /** Перерисовка — после короткой паузы в наборе. */
    private final Timer typing = new Timer(200, e -> send());
    private final Timer caret = new Timer(120, e -> caretMoved());
    private Session session;
    private XamlModel model;
    private ActionToolbar bar;
    private XamlToolbox toolbox;
    private JComponent properties;
    private String failure;

    XamlEditor(Project project, VirtualFile file, TextEditor text) {
        this.project = project;
        this.file = file;
        this.text = text;
        typing.setRepeats(false);
        caret.setRepeats(false);
        String executable = Designer.previewExecutable();
        if (executable == null) {
            root.add(new JLabel("Не найден rustxaml-preview: пересоберите плагин (build.ps1)"));
            return;
        }
        try {
            session = new Session(executable, file.toNioPath());
        } catch (IOException e) {
            root.add(new JLabel("Просмотр не запустился: " + e.getMessage()));
            return;
        }
        model = new XamlModel(session, this);
        file.putUserData(MODEL, model);
        model.setScreenScale(JBUIScale.sysScale(root));
        toolbox = new XamlToolbox(model);
        properties = new XamlProperties(model);
        status.setBorder(BorderFactory.createEmptyBorder(3, 8, 3, 8));
        root.add(toolbar(), BorderLayout.NORTH);
        root.add(new JBScrollPane(model.canvas()));
        root.add(status, BorderLayout.SOUTH);

        Editor editor = text.getEditor();
        editor.getDocument().addDocumentListener(new DocumentListener() {
            @Override
            public void documentChanged(@NotNull DocumentEvent event) {
                typing.restart();
            }
        }, this);
        editor.getCaretModel().addCaretListener(new CaretListener() {
            @Override
            public void caretPositionChanged(@NotNull CaretEvent event) {
                caret.restart();
            }
        }, this);
        send();
    }

    private void send() {
        if (model != null) {
            model.setText(text.getEditor().getDocument().getText());
        }
    }

    private void caretMoved() {
        // Пока текст не отрисован, места в нём ещё старые.
        if (model != null && !typing.isRunning()) {
            model.caretMoved(text.getEditor().getCaretModel().getOffset());
        }
    }

    private JComponent toolbar() {
        DefaultActionGroup group = new DefaultActionGroup();
        group.add(new DumbAwareToggleAction("Тёмная тема", "Показать окно в тёмной теме", AllIcons.Actions.IntentionBulbGrey) {
            @Override
            public boolean isSelected(@NotNull AnActionEvent e) {
                return Boolean.TRUE.equals(model.dark());
            }

            @Override
            public void setSelected(@NotNull AnActionEvent e, boolean value) {
                model.setDark(value);
            }

            @Override
            public @NotNull ActionUpdateThread getActionUpdateThread() {
                return ActionUpdateThread.EDT;
            }
        });
        group.addSeparator();
        group.add(action("Уменьшить", AllIcons.General.ZoomOut, () -> model.setZoom(model.zoom() / 1.25)));
        group.add(action("Увеличить", AllIcons.General.ZoomIn, () -> model.setZoom(model.zoom() * 1.25)));
        group.add(action("Настоящий размер", AllIcons.General.ActualZoom, () -> model.setZoom(1)));
        group.addSeparator();
        group.add(action("Удалить элемент", AllIcons.Actions.GC, () -> model.delete()));
        group.add(action("Копия элемента", AllIcons.Actions.Copy, () -> model.duplicate()));
        DefaultActionGroup align = new DefaultActionGroup("Выровнять по последнему выбранному", true);
        align.getTemplatePresentation().setIcon(AllIcons.Graph.Layout);
        String[][] ways = {{"По левому краю", "left"}, {"По центру", "center"}, {"По правому краю", "right"}, null,
                {"По верхнему краю", "top"}, {"По середине", "middle"}, {"По нижнему краю", "bottom"}, null,
                {"Одинаковая ширина", "width"}, {"Одинаковая высота", "height"}};
        for (String[] way : ways) {
            if (way == null) {
                align.addSeparator();
            } else {
                align.add(action(way[0], null, () -> model.align(way[1])));
            }
        }
        group.add(align);
        group.add(action("Создать обработчик", AllIcons.Actions.Lightning,
                () -> model.createHandler(text.getEditor().getCaretModel().getOffset(), null)));
        group.add(action("Toolbox и Properties", AllIcons.Toolwindows.ToolWindowPalette, () -> SideWindow.open(project)));
        group.add(action("Запустить", AllIcons.Actions.Execute, () -> Designer.cargoRun(project, file)));
        bar = ActionManager.getInstance().createActionToolbar("RustXamlPreview", group, true);
        bar.setTargetComponent(root);
        return bar.getComponent();
    }

    private static DumbAwareAction action(String name, Icon icon, Runnable run) {
        return new DumbAwareAction(name, null, icon) {
            @Override
            public void actionPerformed(@NotNull AnActionEvent e) {
                run.run();
            }

            @Override
            public @NotNull ActionUpdateThread getActionUpdateThread() {
                return ActionUpdateThread.EDT;
            }
        };
    }

    @Override
    public void updated() {
        List<XamlModel.Problem> problems = model.problems();
        if (!problems.isEmpty()) {
            XamlModel.Problem first = problems.get(0);
            String more = problems.size() > 1 ? "  (ещё " + (problems.size() - 1) + ")" : "";
            status.setIcon(AllIcons.General.Error);
            status.setText((first.own() ? "Строка " + first.line() + ": " : "") + first.message() + more);
        } else if (!model.warnings().isEmpty()) {
            status.setIcon(AllIcons.General.Warning);
            status.setText(model.warnings().get(0));
        } else {
            status.setIcon(null);
            status.setText(Math.round(model.zoom() * 100) + " %");
        }
        ApplicationManager.getApplication().invokeLater(() -> {
            if (project.isDisposed() || !file.isValid()) {
                return;
            }
            PsiFile psi = PsiDocumentManager.getInstance(project).getPsiFile(text.getEditor().getDocument());
            if (psi != null) {
                DaemonCodeAnalyzer.getInstance(project).restart(psi, "rustxaml");
            }
        });
        // Картинка новая: рамка и свойства должны ей соответствовать.
        if (!typing.isRunning()) {
            model.caretMoved(text.getEditor().getCaretModel().getOffset());
        }
    }

    @Override
    public void edit(String name, List<XamlModel.Edit> edits, int select) {
        Document document = text.getEditor().getDocument();
        ApplicationManager.getApplication().invokeLater(() -> {
            WriteCommandAction.runWriteCommandAction(project, name, null, () -> {
                for (XamlModel.Edit e : edits) {
                    document.replaceString(e.start(), e.end(), e.text());
                }
            });
            text.getEditor().getCaretModel().moveToOffset(Math.min(select, document.getTextLength()));
            text.getEditor().getScrollingModel().scrollToCaret(ScrollType.MAKE_VISIBLE);
            // Свою правку показываем сразу, не дожидаясь паузы в наборе.
            typing.stop();
            send();
        }, project.getDisposed());
    }

    JComponent toolbox() {
        return toolbox;
    }

    JComponent properties() {
        return properties;
    }

    @Override
    public void picked(int start, int end) {
        Editor editor = text.getEditor();
        if (start <= editor.getDocument().getTextLength()) {
            editor.getCaretModel().moveToOffset(start);
            editor.getScrollingModel().scrollToCaret(ScrollType.MAKE_VISIBLE);
        }
    }

    @Override
    public void handler(Integer offset, String added, String code, int line) {
        ApplicationManager.getApplication().invokeLater(() -> {
            Document document = text.getEditor().getDocument();
            if (offset != null && offset <= document.getTextLength()) {
                WriteCommandAction.runWriteCommandAction(project, "Обработчик события", null,
                        () -> document.insertString(offset, added));
            }
            FileDocumentManager.getInstance().saveAllDocuments();
            Designer.showLine(project, Path.of(code), line);
        }, project.getDisposed());
    }

    @Override
    public void failed(String message) {
        status.setIcon(AllIcons.General.Error);
        status.setText(message);
        failure = message;
    }

    /** Последняя неполадка самого просмотра. */
    String failure() {
        return failure;
    }

    @Override
    public void selectNotify() {
        // Стили, данные и свои контролы могли измениться в других файлах.
        send();
        if (toolbox != null) {
            toolbox.refresh();
        }
    }

    @Override
    public @NotNull JComponent getComponent() {
        return root;
    }

    @Override
    public JComponent getPreferredFocusedComponent() {
        return model == null ? root : model.canvas();
    }

    @Override
    public @NotNull String getName() {
        return "Просмотр";
    }

    @Override
    public @NotNull VirtualFile getFile() {
        return file;
    }

    @Override
    public void setState(@NotNull FileEditorState state) {
    }

    @Override
    public boolean isModified() {
        return false;
    }

    @Override
    public boolean isValid() {
        return file.isValid();
    }

    @Override
    public void addPropertyChangeListener(@NotNull PropertyChangeListener listener) {
    }

    @Override
    public void removePropertyChangeListener(@NotNull PropertyChangeListener listener) {
    }

    @Override
    public void dispose() {
        typing.stop();
        caret.stop();
        if (session != null) {
            if (file.getUserData(MODEL) == model) {
                file.putUserData(MODEL, null);
            }
            session.close();
        }
    }
}
