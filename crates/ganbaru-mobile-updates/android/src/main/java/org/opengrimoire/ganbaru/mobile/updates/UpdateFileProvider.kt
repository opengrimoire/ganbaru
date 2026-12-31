package org.opengrimoire.ganbaru.mobile.updates

import androidx.core.content.FileProvider

/**
 * Shares the verified update APK with Android's install screen, one read grant at a time.
 *
 * A class of its own keeps the authority and the shared folder apart from the app's general
 * `FileProvider`.
 */
internal class UpdateFileProvider : FileProvider()
