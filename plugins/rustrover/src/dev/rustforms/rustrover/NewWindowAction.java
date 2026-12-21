package dev.rustforms.rustrover;

import com.intellij.notification.NotificationType;
import com.intellij.openapi.actionSystem.ActionUpdateThread;
import com.intellij.openapi.actionSystem.AnActionEvent;
import com.intellij.openapi.actionSystem.CommonDataKeys;
import com.intellij.openapi.fileEditor.FileEditorManager;
import com.intellij.openapi.project.DumbAwareAction;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.ui.Messages;
import com.intellij.openapi.vfs.VirtualFile;
import org.jetbrains.annotations.NotNull;

/** New → RustXaml Window: разметка, код и пример данных. */
public final class NewWindowAction extends DumbAwareAction {
    private static VirtualFile directoryOf(AnActionEvent e) {
        VirtualFile file = e.getData(CommonDataKeys.VIRTUAL_FILE);
        if (file == null) {
            return null;
        }
        return file.isDirectory() ? file : file.getParent();
    }

    @Override
    public @NotNull ActionUpdateThread getActionUpdateThread() {
        return ActionUpdateThread.BGT;
    }

    @Override
    public void update(@NotNull AnActionEvent e) {
        e.getPresentation().setEnabledAndVisible(e.getProject() != null && directoryOf(e) != null);
    }

    @Override
    public void actionPerformed(@NotNull AnActionEvent e) {
        Project project = e.getProject();
        VirtualFile directory = directoryOf(e);
        if (project == null || directory == null) {
            return;
        }
        String name = Messages.showInputDialog(project, "Имя структуры окна:", "New RustXaml Window",
                null, "SecondWindow", null);
        if (name == null || name.isBlank()) {
            return;
        }
        VirtualFile window = Designer.run(project, Designer.previewExecutable(), "new",
                directory.toNioPath().toString(), name.strip());
        if (window == null) {
            return;
        }
        Designer.notify(project, "Окно создано. Добавьте <b>mod " + window.getNameWithoutExtension()
                + ";</b> в main.rs", NotificationType.INFORMATION);
        FileEditorManager.getInstance(project).openFile(window, true);
    }
}
