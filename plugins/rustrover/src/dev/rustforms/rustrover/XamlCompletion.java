package dev.rustforms.rustrover;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.intellij.codeInsight.AutoPopupController;
import com.intellij.codeInsight.completion.CompletionContributor;
import com.intellij.codeInsight.completion.CompletionParameters;
import com.intellij.codeInsight.completion.CompletionResultSet;
import com.intellij.codeInsight.completion.InsertionContext;
import com.intellij.codeInsight.completion.PrioritizedLookupElement;
import com.intellij.codeInsight.editorActions.TypedHandlerDelegate;
import com.intellij.codeInsight.lookup.LookupElementBuilder;
import com.intellij.icons.AllIcons;
import com.intellij.openapi.editor.Editor;
import com.intellij.openapi.progress.ProgressManager;
import com.intellij.openapi.project.DumbAware;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.vfs.VirtualFile;
import com.intellij.psi.PsiFile;
import dev.rustforms.rustrover.ui.XamlModel;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import javax.swing.Icon;
import org.jetbrains.annotations.NotNull;

/** Подсказки в разметке: теги, свойства, значения, ресурсы и поля модели. */
public final class XamlCompletion extends CompletionContributor implements DumbAware {
    @Override
    public void fillCompletionVariants(@NotNull CompletionParameters parameters, @NotNull CompletionResultSet result) {
        VirtualFile file = parameters.getOriginalFile().getVirtualFile();
        XamlModel model = file == null ? null : file.getUserData(XamlEditor.MODEL);
        if (!XamlEditorProvider.isXaml(file) || model == null) {
            return;
        }
        String text = parameters.getEditor().getDocument().getText();
        int offset = parameters.getOffset();
        CompletableFuture<JsonObject> answer = new CompletableFuture<>();
        model.complete(text, offset, answer::complete);
        JsonObject reply = wait(answer);
        if (reply == null || !reply.has("items")) {
            return;
        }
        int from = reply.get("from").getAsInt();
        CompletionResultSet own = result.withPrefixMatcher(text.substring(Math.min(from, offset), offset));
        int order = reply.getAsJsonArray("items").size();
        for (JsonElement element : reply.getAsJsonArray("items")) {
            JsonObject item = element.getAsJsonObject();
            String insert = item.get("insert").getAsString();
            own.addElement(PrioritizedLookupElement.withPriority(
                    LookupElementBuilder.create(item.get("label").getAsString())
                            .withIcon(icon(item.get("kind").getAsString()))
                            .withTailText("  " + item.get("doc").getAsString(), true)
                            .withInsertHandler((context, chosen) -> insert(context, insert)),
                    order--));
        }
        // Подсказки обычного XML здесь только мешают.
        result.stopHere();
    }

    /** Ждёт ответ, не мешая отменить подсказки. */
    private static JsonObject wait(CompletableFuture<JsonObject> answer) {
        for (int i = 0; i < 60; i++) {
            ProgressManager.checkCanceled();
            try {
                return answer.get(25, TimeUnit.MILLISECONDS);
            } catch (TimeoutException e) {
                // Ещё не готово.
            } catch (ExecutionException e) {
                return null;
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return null;
            }
        }
        return null;
    }

    /** Вставляет текст подсказки; {@code |} — место курсора. */
    private static void insert(InsertionContext context, String insert) {
        int caret = insert.indexOf('|');
        String text = caret < 0 ? insert : insert.substring(0, caret) + insert.substring(caret + 1);
        var document = context.getDocument();
        int start = context.getStartOffset();
        int end = context.getTailOffset();
        // Кавычка или скобка могли уже стоять за курсором.
        CharSequence rest = document.getCharsSequence();
        for (String tail : new String[] {"}", ">"}) {
            if (text.endsWith(tail) && end < rest.length() && rest.charAt(end) == tail.charAt(0)) {
                end++;
            }
        }
        document.replaceString(start, end, text);
        context.getEditor().getCaretModel().moveToOffset(start + (caret < 0 ? text.length() : caret));
        if (caret >= 0) {
            AutoPopupController.getInstance(context.getProject()).scheduleAutoPopup(context.getEditor());
        }
    }

    private static Icon icon(String kind) {
        return switch (kind) {
            case "element" -> AllIcons.Nodes.Tag;
            case "event" -> AllIcons.Actions.Lightning;
            case "field" -> AllIcons.Nodes.Field;
            case "resource" -> AllIcons.Nodes.ResourceBundle;
            case "value" -> AllIcons.Nodes.Enum;
            default -> AllIcons.Nodes.Property;
        };
    }

    /** Открывает подсказки сразу после знаков, с которых начинается новое слово разметки. */
    public static final class Typed extends TypedHandlerDelegate {
        @Override
        public @NotNull Result checkAutoPopup(char typed, @NotNull Project project, @NotNull Editor editor, @NotNull PsiFile file) {
            if (XamlEditorProvider.isXaml(file.getVirtualFile()) && "< \"{./".indexOf(typed) >= 0) {
                AutoPopupController.getInstance(project).scheduleAutoPopup(editor);
                return Result.STOP;
            }
            return Result.CONTINUE;
        }
    }
}
