package app.privatebrowser.ui

/**
 * What the address field holds: the text the user typed and, after it, the
 * rest of a host they know ("git" + "hub.com/"). The core finds the host;
 * this only decides when the keyboard's last change allows showing it.
 */
data class AddressDraft(
    val text: String,
    /** The user types forward, so the core may complete the host. */
    val completing: Boolean = false,
    private val completion: String? = null,
) {
    /** Shown after the typed text, never part of it. */
    val rest: String
        get() = completion?.takeIf { completing }?.drop(text.length).orEmpty()

    /** What Enter opens: always what the field shows. */
    val enter: String get() = text + rest

    /** The keyboard changed the text to [new]. */
    fun edited(new: String, cursorAtEnd: Boolean): AddressDraft = when {
        new == text -> this
        // The first delete only refuses the completion.
        rest.isNotEmpty() && new == text.dropLast(1) -> AddressDraft(text)
        !cursorAtEnd || text.startsWith(new) -> AddressDraft(new)
        // Keep a completion that still fits, so it does not flicker.
        else -> AddressDraft(
            new, completing = true,
            completion?.takeIf { it.length > new.length && it.startsWith(new, ignoreCase = true) },
        )
    }

    /** The core's answer for [input]; too late when the text moved on. */
    fun completed(input: String, completion: String?): AddressDraft =
        if (completing && input == text) copy(completion = completion) else this
}
