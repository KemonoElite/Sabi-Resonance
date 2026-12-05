package io.github.kemonoelite.sabiresonance

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PromptDelegate
import org.mozilla.geckoview.GeckoSession.PromptDelegate.AlertPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.ButtonPrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.ChoicePrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.FilePrompt
import org.mozilla.geckoview.GeckoSession.PromptDelegate.PromptResponse

/**
 * Dialogs the page asks for. GeckoView leaves these to the app: without
 * them, photo uploads, <select> menus and confirm() boxes do nothing.
 * Create it in the activity's onCreate (it registers an activity result).
 */
class Prompts(private val activity: ComponentActivity) : PromptDelegate {
    private var pendingFile: Pair<FilePrompt, GeckoResult<PromptResponse>>? = null

    private val pickFiles = activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { res ->
        val (prompt, result) = pendingFile ?: return@registerForActivityResult
        pendingFile = null
        val data = res.data
        if (res.resultCode != Activity.RESULT_OK || data == null) {
            result.complete(prompt.dismiss())
            return@registerForActivityResult
        }
        val clip = data.clipData
        val uris: List<Uri> = if (clip != null) (0 until clip.itemCount).map { clip.getItemAt(it).uri } else listOfNotNull(data.data)
        result.complete(
            when {
                uris.isEmpty() -> prompt.dismiss()
                prompt.type == FilePrompt.Type.MULTIPLE -> prompt.confirm(activity, uris.toTypedArray())
                else -> prompt.confirm(activity, uris[0])
            },
        )
    }

    override fun onFilePrompt(session: GeckoSession, prompt: FilePrompt): GeckoResult<PromptResponse> {
        pendingFile?.let { (p, r) -> r.complete(p.dismiss()) }
        val result = GeckoResult<PromptResponse>()
        pendingFile = prompt to result
        val mimes = prompt.mimeTypes?.filter { it.isNotBlank() }?.toTypedArray() ?: emptyArray()
        val intent = Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE)
        intent.type = if (mimes.size == 1) mimes[0] else "*/*"
        if (mimes.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, mimes)
        if (prompt.type == FilePrompt.Type.MULTIPLE) intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        pickFiles.launch(Intent.createChooser(intent, null))
        return result
    }

    override fun onAlertPrompt(session: GeckoSession, prompt: AlertPrompt): GeckoResult<PromptResponse> {
        val result = GeckoResult<PromptResponse>()
        AlertDialog.Builder(activity)
            .setTitle(prompt.title)
            .setMessage(prompt.message)
            .setPositiveButton(android.R.string.ok) { _, _ -> result.complete(prompt.dismiss()) }
            .setOnCancelListener { result.complete(prompt.dismiss()) }
            .show()
        return result
    }

    override fun onButtonPrompt(session: GeckoSession, prompt: ButtonPrompt): GeckoResult<PromptResponse> {
        val result = GeckoResult<PromptResponse>()
        AlertDialog.Builder(activity)
            .setTitle(prompt.title)
            .setMessage(prompt.message)
            .setPositiveButton(android.R.string.ok) { _, _ -> result.complete(prompt.confirm(ButtonPrompt.Type.POSITIVE)) }
            .setNegativeButton(android.R.string.cancel) { _, _ -> result.complete(prompt.confirm(ButtonPrompt.Type.NEGATIVE)) }
            .setOnCancelListener { result.complete(prompt.dismiss()) }
            .show()
        return result
    }

    /** <select> menus: shown as a list (groups flattened). */
    override fun onChoicePrompt(session: GeckoSession, prompt: ChoicePrompt): GeckoResult<PromptResponse> {
        val result = GeckoResult<PromptResponse>()
        val flat = mutableListOf<ChoicePrompt.Choice>()
        fun add(choices: Array<out ChoicePrompt.Choice>?) {
            choices?.forEach { c ->
                if (c.items != null) add(c.items) else if (!c.separator) flat += c
            }
        }
        add(prompt.choices)
        val labels = flat.map { it.label }.toTypedArray()
        val builder = AlertDialog.Builder(activity).setTitle(prompt.title)
            .setOnCancelListener { result.complete(prompt.dismiss()) }
        if (prompt.type == ChoicePrompt.Type.MULTIPLE) {
            val checked = flat.map { it.selected }.toBooleanArray()
            builder.setMultiChoiceItems(labels, checked) { _, which, isChecked -> checked[which] = isChecked }
                .setPositiveButton(android.R.string.ok) { _, _ ->
                    result.complete(prompt.confirm(flat.filterIndexed { i, _ -> checked[i] }.toTypedArray()))
                }
        } else {
            builder.setSingleChoiceItems(labels, flat.indexOfFirst { it.selected }) { dialog, which ->
                dialog.dismiss()
                result.complete(prompt.confirm(flat[which]))
            }
        }
        builder.show()
        return result
    }
}
