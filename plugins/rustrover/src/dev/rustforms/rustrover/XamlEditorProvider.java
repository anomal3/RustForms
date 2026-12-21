package dev.rustforms.rustrover;

import com.intellij.openapi.fileEditor.FileEditor;
import com.intellij.openapi.fileEditor.FileEditorPolicy;
import com.intellij.openapi.fileEditor.FileEditorProvider;
import com.intellij.openapi.fileEditor.TextEditor;
import com.intellij.openapi.fileEditor.TextEditorWithPreview;
import com.intellij.openapi.fileEditor.impl.text.TextEditorProvider;
import com.intellij.openapi.project.DumbAware;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.vfs.VirtualFile;
import org.jetbrains.annotations.NotNull;

/** Файлы .xaml: слева текст, справа живой просмотр. */
public final class XamlEditorProvider implements FileEditorProvider, DumbAware {
    static boolean isXaml(VirtualFile file) {
        return file != null && "xaml".equalsIgnoreCase(file.getExtension());
    }

    @Override
    public boolean accept(@NotNull Project project, @NotNull VirtualFile file) {
        return isXaml(file) && file.isInLocalFileSystem();
    }

    @Override
    public @NotNull FileEditor createEditor(@NotNull Project project, @NotNull VirtualFile file) {
        TextEditor text = (TextEditor) TextEditorProvider.getInstance().createEditor(project, file);
        return new TextEditorWithPreview(text, new XamlEditor(project, file, text), "RustXaml",
                TextEditorWithPreview.Layout.SHOW_EDITOR_AND_PREVIEW);
    }

    @Override
    public @NotNull String getEditorTypeId() {
        return "rustxaml-editor";
    }

    @Override
    public @NotNull FileEditorPolicy getPolicy() {
        return FileEditorPolicy.HIDE_DEFAULT_EDITOR;
    }
}
