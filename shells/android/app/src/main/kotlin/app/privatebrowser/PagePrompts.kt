package app.privatebrowser

import android.app.AlertDialog
import android.app.DatePickerDialog
import android.app.Dialog
import android.app.TimePickerDialog
import android.content.Intent
import android.text.InputType
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.EditText
import android.widget.LinearLayout
import app.privatebrowser.ui.withoutLearning
import java.util.Calendar
import java.util.Locale
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PromptDelegate
import org.mozilla.geckoview.GeckoSession.PromptDelegate.AlertPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.AuthPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.BeforeUnloadPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.ButtonPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.ChoicePrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.DateTimePrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.FilePrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.PopupPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.PromptResponse
import org.mozilla.geckoview.GeckoSession.PromptDelegate.RepostConfirmPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.TextPrompt

/** The dialogs pages may open: alerts, menus, sign-in, dates and files. */
class PagePrompts(private val page: PageUi) : PromptDelegate {
    /** The user stays on the page, so the load that asked never starts. */
    var onStay: (GeckoSession) -> Unit = {}

    override fun onAlertPrompt(session: GeckoSession, prompt: AlertPrompt) =
        show(session, prompt) { done ->
            setTitle(prompt.title).setMessage(prompt.message)
                .setPositiveButton(android.R.string.ok) { _, _ -> done(prompt.dismiss()) }
        }

    override fun onButtonPrompt(session: GeckoSession, prompt: ButtonPrompt) =
        show(session, prompt) { done ->
            setTitle(prompt.title).setMessage(prompt.message)
                .setPositiveButton(android.R.string.ok) { _, _ ->
                    done(prompt.confirm(ButtonPrompt.Type.POSITIVE))
                }
                .setNegativeButton(android.R.string.cancel) { _, _ ->
                    done(prompt.confirm(ButtonPrompt.Type.NEGATIVE))
                }
        }

    override fun onTextPrompt(session: GeckoSession, prompt: TextPrompt) =
        show(session, prompt) { done ->
            val field = EditText(context).withoutLearning().apply { setText(prompt.defaultValue) }
            setTitle(prompt.title).setMessage(prompt.message).setView(padded(field))
                .setPositiveButton(android.R.string.ok) { _, _ ->
                    done(prompt.confirm(field.text.toString()))
                }
                .setNegativeButton(android.R.string.cancel) { _, _ -> done(prompt.dismiss()) }
        }

    override fun onAuthPrompt(session: GeckoSession, prompt: AuthPrompt) =
        show(session, prompt) { done ->
            val options = prompt.authOptions
            val onlyPassword = options.flags and AuthPrompt.AuthOptions.Flags.ONLY_PASSWORD != 0
            val name = EditText(context).withoutLearning().apply {
                setHint(R.string.auth_user)
                setText(options.username)
            }
            val password = EditText(context).withoutLearning().apply {
                setHint(R.string.auth_password)
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            }
            val fields = if (onlyPassword) arrayOf(password) else arrayOf(name, password)
            setTitle(prompt.title ?: context.getString(R.string.auth_title))
                .setMessage(prompt.message).setView(padded(*fields))
                .setPositiveButton(R.string.auth_sign_in) { _, _ ->
                    val typed = password.text.toString()
                    done(
                        if (onlyPassword) prompt.confirm(typed)
                        else prompt.confirm(name.text.toString(), typed)
                    )
                }
                .setNegativeButton(android.R.string.cancel) { _, _ -> done(prompt.dismiss()) }
        }

    override fun onChoicePrompt(session: GeckoSession, prompt: ChoicePrompt) =
        show(session, prompt) { done ->
            // Groups become headings; their items follow, slightly indented.
            val rows = prompt.choices.flatMap { choice ->
                val items = choice.items
                if (items == null) listOf(choice to choice.label)
                else listOf(null to choice.label) + items.map { it to "    ${it.label}" }
            }.filterNot { it.first?.separator == true }
            val labels = rows.map { it.second }.toTypedArray()
            setTitle(prompt.title)
            if (prompt.type == ChoicePrompt.Type.MULTIPLE) {
                val on = BooleanArray(rows.size) { rows[it].first?.selected == true }
                setMultiChoiceItems(labels, on) { _, i, checked -> on[i] = checked }
                setPositiveButton(android.R.string.ok) { _, _ ->
                    val chosen = rows.mapIndexedNotNull { i, row ->
                        row.first?.takeIf { on[i] && !it.disabled }?.id
                    }
                    done(prompt.confirm(chosen.toTypedArray()))
                }
            } else {
                val now = rows.indexOfFirst { it.first?.selected == true }
                setSingleChoiceItems(labels, now) { dialog, i ->
                    val choice = rows[i].first
                    if (choice != null && !choice.disabled) {
                        done(prompt.confirm(choice.id))
                        dialog.dismiss()
                    }
                }
            }
            setNegativeButton(android.R.string.cancel) { _, _ -> done(prompt.dismiss()) }
        }

    override fun onDateTimePrompt(
        session: GeckoSession,
        prompt: DateTimePrompt,
    ): GeckoResult<PromptResponse> {
        val activity = page.activity ?: return GeckoResult.fromValue(prompt.dismiss())
        val answer = Answer(prompt)
        val now = Calendar.getInstance()
        val type = prompt.type
        val pickTime = { date: String ->
            TimePickerDialog(activity, { _, hour, minute ->
                answer.give(prompt.confirm(date + format("%02d:%02d", hour, minute)))
            }, now[Calendar.HOUR_OF_DAY], now[Calendar.MINUTE], true).apply {
                setOnDismissListener { answer.give(null) }
            }.present(session)
        }
        if (type == DateTimePrompt.Type.TIME) {
            pickTime("")
            return answer.result
        }
        var picked = false
        DatePickerDialog(activity, { _, year, month, day ->
            picked = true
            val date = format("%04d-%02d-%02d", year, month + 1, day)
            when (type) {
                DateTimePrompt.Type.DATETIME_LOCAL -> pickTime("${date}T")
                DateTimePrompt.Type.MONTH -> answer.give(prompt.confirm(date.take(7)))
                DateTimePrompt.Type.WEEK -> {
                    val at = java.time.LocalDate.of(year, month + 1, day)
                    val iso = java.time.temporal.WeekFields.ISO
                    answer.give(
                        prompt.confirm(
                            format("%04d-W%02d", at[iso.weekBasedYear()], at[iso.weekOfWeekBasedYear()])
                        )
                    )
                }
                else -> answer.give(prompt.confirm(date))
            }
        }, now[Calendar.YEAR], now[Calendar.MONTH], now[Calendar.DAY_OF_MONTH]).apply {
            setOnDismissListener { if (!picked) answer.give(null) }
        }.present(session)
        return answer.result
    }

    override fun onFilePrompt(
        session: GeckoSession,
        prompt: FilePrompt,
    ): GeckoResult<PromptResponse> {
        val activity = page.activity ?: return GeckoResult.fromValue(prompt.dismiss())
        val answer = Answer(prompt)
        val types = prompt.mimeTypes.orEmpty().filter { '/' in it }.toTypedArray()
        val multiple = prompt.type == FilePrompt.Type.MULTIPLE
        val intent = Intent(Intent.ACTION_GET_CONTENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(types.singleOrNull() ?: "*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
        if (types.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, types)
        page.chooseFiles(intent) { uris ->
            answer.give(
                when {
                    uris.isEmpty() -> null
                    multiple -> prompt.confirm(activity, uris.toTypedArray())
                    else -> prompt.confirm(activity, uris.first())
                }
            )
        }
        return answer.result
    }

    override fun onBeforeUnloadPrompt(session: GeckoSession, prompt: BeforeUnloadPrompt) =
        askToGo(session, prompt) { done ->
            setTitle(R.string.leave_title).setMessage(R.string.leave_message)
                .setPositiveButton(R.string.leave_yes) { _, _ ->
                    done(AllowOrDeny.ALLOW)
                }
                .setNegativeButton(R.string.leave_no) { _, _ ->
                    done(AllowOrDeny.DENY)
                }
        }

    override fun onRepostConfirmPrompt(session: GeckoSession, prompt: RepostConfirmPrompt) =
        askToGo(session, prompt) { done ->
            setTitle(R.string.resend_title).setMessage(R.string.resend_message)
                .setPositiveButton(R.string.resend_yes) { _, _ ->
                    done(AllowOrDeny.ALLOW)
                }
                .setNegativeButton(android.R.string.cancel) { _, _ ->
                    done(AllowOrDeny.DENY)
                }
        }

    // Windows a page opens by itself stay closed.
    override fun onPopupPrompt(session: GeckoSession, prompt: PopupPrompt) =
        GeckoResult.fromValue(prompt.confirm(AllowOrDeny.DENY))

    /** One answer per prompt: dismissing the dialog counts only if first. */
    private class Answer(private val prompt: PromptDelegate.BasePrompt) {
        val result = GeckoResult<PromptResponse>()
        private var given = false

        fun give(response: PromptResponse?) {
            if (given) return
            given = true
            result.complete(response ?: prompt.dismiss())
        }
    }

    /** A private page's dialog stays out of screenshots, like the page. */
    private fun Dialog.present(session: GeckoSession) {
        if (session.settings.usePrivateMode) {
            window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        show()
    }

    /**
     * A question whose "no", in any form, cancels a load. Gecko reports
     * nothing then, and the tab would keep the address it never went to.
     */
    private fun askToGo(
        session: GeckoSession,
        prompt: PromptDelegate.BasePrompt,
        build: AlertDialog.Builder.(done: (AllowOrDeny) -> Unit) -> Unit,
    ): GeckoResult<PromptResponse> {
        var goes = false
        val result = show(session, prompt) { done ->
            build { answer ->
                goes = answer == AllowOrDeny.ALLOW
                done(
                    if (prompt is BeforeUnloadPrompt) prompt.confirm(answer)
                    else (prompt as RepostConfirmPrompt).confirm(answer)
                )
            }
        }
        result.accept { if (!goes) onStay(session) }
        return result
    }

    private fun show(
        session: GeckoSession,
        prompt: PromptDelegate.BasePrompt,
        build: AlertDialog.Builder.(done: (PromptResponse) -> Unit) -> Unit,
    ): GeckoResult<PromptResponse> {
        val activity = page.activity ?: return GeckoResult.fromValue(prompt.dismiss())
        val answer = Answer(prompt)
        val builder = AlertDialog.Builder(activity)
        builder.build(answer::give)
        builder.setOnDismissListener { answer.give(null) }
        builder.create().present(session)
        return answer.result
    }

    private fun AlertDialog.Builder.padded(vararg fields: EditText) =
        LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            val side = resources.getDimensionPixelSize(R.dimen.dialog_padding)
            setPadding(side, 0, side, 0)
            fields.forEach {
                addView(it, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            }
        }

    // Values for the page, not for the user: always ASCII digits.
    private fun format(pattern: String, vararg args: Any) =
        String.format(Locale.ROOT, pattern, *args)
}
