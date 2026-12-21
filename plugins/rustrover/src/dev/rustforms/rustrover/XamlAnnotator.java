package dev.rustforms.rustrover;

import com.intellij.codeInsight.daemon.impl.HighlightInfo;
import com.intellij.codeInsight.daemon.impl.HighlightInfoFilter;
import com.intellij.lang.annotation.AnnotationHolder;
import com.intellij.lang.annotation.ExternalAnnotator;
import com.intellij.lang.annotation.HighlightSeverity;
import com.intellij.openapi.editor.Editor;
import com.intellij.openapi.util.TextRange;
import com.intellij.openapi.vfs.VirtualFile;
import com.intellij.psi.PsiFile;
import dev.rustforms.rustrover.ui.XamlModel;
import java.util.List;
import org.jetbrains.annotations.NotNull;

/** Подчёркивает ошибки, найденные программой просмотра: они те же, что при сборке. */
public final class XamlAnnotator extends ExternalAnnotator<List<XamlModel.Problem>, List<XamlModel.Problem>> {
    /** Невидимая метка своих сообщений: чужие проверки XML о нашей разметке не знают. */
    private static final String MARK = "\u2060";

    @Override
    public List<XamlModel.Problem> collectInformation(@NotNull PsiFile file, @NotNull Editor editor, boolean hasErrors) {
        return collectInformation(file);
    }

    @Override
    public List<XamlModel.Problem> collectInformation(@NotNull PsiFile file) {
        VirtualFile virtual = file.getVirtualFile();
        XamlModel model = virtual == null ? null : virtual.getUserData(XamlEditor.MODEL);
        return XamlEditorProvider.isXaml(virtual) && model != null ? model.problems() : null;
    }

    @Override
    public List<XamlModel.Problem> doAnnotate(List<XamlModel.Problem> problems) {
        return problems;
    }

    @Override
    public void apply(@NotNull PsiFile file, List<XamlModel.Problem> problems, @NotNull AnnotationHolder holder) {
        if (problems == null) {
            return;
        }
        int length = file.getTextLength();
        for (XamlModel.Problem p : problems) {
            // Ошибка в подключённом файле показывается в начале этого.
            int start = p.own() ? Math.min(p.start(), Math.max(0, length - 1)) : 0;
            int end = p.own() ? Math.min(Math.max(p.end(), start + 1), length) : Math.min(1, length);
            if (start < end) {
                holder.newAnnotation(HighlightSeverity.ERROR, MARK + p.message()).range(new TextRange(start, end)).create();
            }
        }
    }

    /** Убирает замечания обычных проверок XML: незнакомые пространства имён, схемы и подобное. */
    public static final class Filter implements HighlightInfoFilter {
        @Override
        public boolean accept(@NotNull HighlightInfo info, PsiFile file) {
            if (file == null || !XamlEditorProvider.isXaml(file.getVirtualFile())) {
                return true;
            }
            String text = info.getDescription();
            return info.getSeverity().compareTo(HighlightSeverity.WEAK_WARNING) < 0
                    || text != null && text.startsWith(MARK);
        }
    }
}
