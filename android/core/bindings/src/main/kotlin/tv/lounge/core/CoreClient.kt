package tv.lounge.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.flowOn

/** Why a core call failed, as the core put it, without the binding's field names. For the log; the screen words it first. */
val Throwable.reason: String
    get() = when (this) {
        is CoreException.Storage -> detail
        is CoreException.Platform -> detail
        is CoreException.Plugin -> detail
        is CoreException.Companion -> detail
        is CoreException.Kids -> detail
        is CoreException.UnknownAction -> "no such item or action: $action"
        is CoreException.DiskFull -> "The TV's storage is full, or would not read or write"
        is PlatformException.Failed -> detail
        else -> message ?: javaClass.simpleName
    }

/**
 * Adapter over the generated [Core]: exposes [HomeSnapshot]s as a [StateFlow] and keeps the
 * generated types out of the UI layer's constructors.
 */
class CoreClient(val core: Core) : SnapshotListener {
    private val _snapshots = MutableStateFlow(core.snapshot())
    val snapshots: StateFlow<HomeSnapshot> = _snapshots.asStateFlow()

    init {
        core.addListener(this)
    }

    override fun onSnapshot(snapshot: HomeSnapshot) {
        _snapshots.value = snapshot
    }

    fun ingestApps(apps: List<AppRecord>) = core.ingestApps(apps)

    fun reportUsage(usage: List<AppUsage>) = core.reportUsage(usage)

    fun command(command: LayoutCommand) = core.command(command)

    /** Keeps a backup of how the TV is set up. It reads and writes files, so it is called off the main thread. */
    fun keepBackup() = core.keepBackup()

    /** Whether settings were lost with a damaged database and the person has not answered yet. */
    fun settingsLost(): Boolean = core.settingsLost()

    /** Says the plugins that come with Lounge are in place, so lost settings can be restored. */
    fun bundledPluginsReady() = core.bundledPluginsReady()

    /** An app's own name while it goes by one the person gave it, or null while it does not. */
    fun ownAppName(packageName: String): String? = runCatching { core.ownAppName(packageName) }.getOrNull()

    /** Does what a tile's action says; a press with nothing to see may come back with words to show. */
    fun perform(action: String): Result<Performed> = runCatching { core.perform(action) }

    /** The QR code that leads to [text], as modules for the screen to draw. */
    fun qrCode(text: String): Result<QrCode> = runCatching { core.qrCode(text) }

    /** The sheet a plugin describes under [id]. Blocks while the plugin answers. */
    fun pluginSheet(plugin: String, id: String): Result<PluginSheet> = runCatching { core.pluginSheet(plugin, id) }

    /** Hands a sheet row's action to its plugin. */
    fun pluginSheetPress(plugin: String, action: String): Result<Performed> = runCatching { core.pluginSheetPress(plugin, action) }

    /** A still picture for a plugin's live view. */
    fun pluginPicture(plugin: String, url: String): Result<ByteArray> = runCatching { core.pluginPicture(plugin, url) }

    /** A new address for the live picture a plugin is showing at [url]. */
    fun pluginLive(plugin: String, url: String): Result<String> = runCatching { core.pluginLive(plugin, url) }

    fun setScreenState(on: Boolean) = core.setScreenState(on)

    /** Whether the TV is awake and its screensaver up, for an address in the home to be told of a change. */
    fun setDeviceState(awake: Boolean, screensaver: Boolean) = core.setDeviceState(awake, screensaver)

    /** The media sessions as they stand, for the home to be told when something plays, is paused or ends. */
    fun tellSessions(sessions: List<SessionRecord>) = core.tellSessions(sessions)

    /** The TV has a network to use again, so plugins whose last refresh reached no server are tried now. */
    fun networkBack() = core.networkBack()

    /** Tells the home that the button called [name] was pressed. */
    fun tellButton(name: String) = core.tellButton(name)

    /** Whether an address in the home is told what happens on this TV. */
    fun tellsHome(): Boolean = runCatching { core.tellsHome() }.getOrDefault(false)

    fun setUtcOffsetMinutes(minutes: Int) = core.setUtcOffsetMinutes(minutes)

    /** When the TV's clock next changes for daylight saving and its minutes from UTC from then; a time of zero says never. */
    fun setNextUtcOffset(atMs: Long, minutes: Int) = core.setNextUtcOffset(atMs, minutes)

    /** Whether the TV shows a 24-hour clock, so the times the core writes match it. */
    fun setClock24h(on: Boolean) = core.setClock24h(on)

    /** The language the screen is shown in, by its tag; what the core and the plugins write follows it. */
    fun setLocale(tag: String) = core.setLocale(tag)

    fun ingestPrograms(programs: List<ProgramRecord>) = core.ingestPrograms(programs)

    fun ingestSessions(sessions: List<SessionRecord>) = core.ingestSessions(sessions)

    fun ingestInputs(inputs: List<InputRecord>) = core.ingestInputs(inputs)

    fun guide(fromMs: Long, hours: UInt): Guide = core.guide(fromMs, hours)

    fun plugins(): List<PluginInfo> = core.plugins()

    /** One plugin as [plugins] has it, or null when it is not installed. */
    fun plugin(id: String): PluginInfo? = core.plugin(id)

    fun screensavers(): List<ShaderScreensaver> = runCatching { core.screensavers() }.getOrDefault(emptyList())

    fun installPlugin(path: String, builtIn: Boolean): Result<PluginInfo> = runCatching { core.installPlugin(path, builtIn) }

    fun removePlugin(id: String) = core.removePlugin(id)

    fun setPluginEnabled(id: String, enabled: Boolean) = core.setPluginEnabled(id, enabled)

    /** Saves one of a plugin's settings. A failure's reason is a sentence saying why it was not kept. */
    fun setPluginSetting(id: String, key: String, value: String?): Result<Unit> = runCatching { core.setPluginSetting(id, key, value) }

    fun refreshPlugin(id: String) = core.refreshPlugin(id)

    /** Has what plugins say of the things at home read again where it is old, for the TV controls over another app. */
    fun refreshSwitches() = core.refreshSwitches()

    fun newPluginCode(id: String) = core.newPluginCode(id)

    /** Forgets the sign-in a plugin keeps on this TV. A failure's reason is a sentence saying why it was not. */
    fun signOutPlugin(id: String): Result<Unit> = runCatching { core.signOutPlugin(id) }

    /** Keeps a sign-in the plugin waits on watched; call it every few seconds while its page shows. */
    fun watchPlugin(id: String) = core.watchPlugin(id)

    fun pluginLog(id: String): List<String> = core.pluginLog(id)

    /**
     * Rows from the search plugins, each plugin's as it answers. It ends with the last answer, or
     * when a newer search takes its place.
     */
    fun searchPluginsAsFound(query: String): Flow<List<Row>> = channelFlow {
        val listener = object : SearchListener {
            override fun onFound(rows: List<Row>) {
                trySend(rows)
            }
        }
        runCatching { core.searchPluginsAsFound(query, listener) }
    }.buffer(Channel.UNLIMITED).flowOn(Dispatchers.IO)

    /** Rows from the search plugins that answer in good time; blocks meanwhile, so call it off the main thread. */
    fun searchPlugins(query: String): List<Row> = runCatching { core.searchPlugins(query) }.getOrDefault(emptyList())

    /** One turn with the AI model behind Ask AI: a chat request as JSON in, its reply as JSON out. Blocks while the model answers. */
    fun chat(request: String): Result<String> = runCatching { core.chat(request) }

    /** One turn as [chat] has it, whose words so far [chatSaid] gives under the name [turn] while it runs. */
    fun chatTurn(request: String, turn: String): Result<String> = runCatching { core.chatTurn(request, turn) }

    /** The words the model has written so far in the turn called [turn], or null when there are none. */
    fun chatSaid(turn: String): String? = runCatching { core.chatSaid(turn) }.getOrNull()

    /** Hands a phone that asked a question the answer Ask AI gave, as JSON. */
    fun askAnswered(answer: String) {
        runCatching { core.askAnswered(answer) }
    }

    /** Kids mode as it stands: on or off, whether a code is set, the apps allowed. */
    fun kidsStatus(): KidsStatus = runCatching { core.kidsStatus() }.getOrDefault(KidsStatus(false, false, emptyList(), null, null))

    /** Lets children open one app, or no longer, leaving the rest of the list as the TV holds it. */
    fun allowKidsApp(packageName: String, allowed: Boolean): Result<Unit> = runCatching { core.allowKidsApp(packageName, allowed) }

    /** Sets the code that leaves Kids mode: four arrow presses, each written U, D, L or R. */
    fun setKidsCode(code: String): Result<Unit> = runCatching { core.setKidsCode(code) }

    /** Turns Kids mode on. A failure's reason is a sentence saying what it still needs. */
    fun startKids(): Result<Unit> = runCatching { core.startKids() }

    /** Tries a code entered on the TV to leave Kids mode. */
    fun leaveKids(code: String): KidsLeave = core.leaveKids(code)

    /** A person did something that shows they are at the TV, which Kids mode's count waits for after a start. */
    fun someoneWatching() = core.someoneWatching()

    /** Tries a code entered on the TV without leaving Kids mode. [KidsLeave.Left] says it was right. */
    fun checkKidsCode(code: String): KidsLeave = core.checkKidsCode(code)

    /** Sets how many minutes may be watched each day in Kids mode, or with null no limit. */
    fun setKidsDaily(minutes: Int?): Result<Unit> = runCatching { core.setKidsDaily(minutes?.toUInt()) }

    /** Sets Kids mode's bedtime, or with null takes it away. */
    fun setKidsBedtime(bedtime: KidsBedtime?): Result<Unit> = runCatching { core.setKidsBedtime(bedtime) }

    /** Gives Kids mode more minutes, up to four hours. Only what a child cannot reach may call this. */
    fun moreKidsTime(minutes: Int): Result<Unit> = runCatching { core.moreKidsTime(minutes.toUInt()) }

    /** Turns Kids mode off without its code. Only what a child cannot reach may call this. */
    fun endKids() = core.endKids()

    /** Starts the wait after which a forgotten code clears itself and Kids mode ends. */
    fun forgotKidsCode(): KidsStatus = core.forgotKidsCode()

    /** Who answers Ask AI, and whether it can now. */
    fun askStatus(): AskStatus = runCatching { core.askStatus() }.getOrDefault(AskStatus(null, false, false))

    /** Chooses the plugin that answers Ask AI, or with null turns Ask AI off. */
    fun setAskPlugin(id: String?) = core.setAskPlugin(id)

    /** What is known of the things with these tile ids beyond what their tiles draw, one answer for each. */
    fun facts(ids: List<String>): List<ItemFacts> = runCatching { core.facts(ids) }.getOrDefault(emptyList())

    fun startCompanion(port: Int): Result<CompanionStatus> = runCatching { core.startCompanion(port.toUShort()) }

    fun stopCompanion() = core.stopCompanion()

    fun companionStatus(): CompanionStatus = core.companionStatus()

    fun companionPairing(): Result<PairingInfo> = runCatching { core.companionPairing() }

    fun companionForgetAll(): Result<Unit> = runCatching { core.companionForgetAll() }

    fun setPermissions(permissions: Permissions) = core.setPermissions(permissions)

    /** What the home says of a new version, or null for nothing. */
    fun setUpdateNotice(notice: UpdateNotice?) = core.setUpdateNotice(notice)

    /** The notice that Lounge lost something on the TV, by its key such as `home`, or null to take it down. */
    fun setLostNotice(lost: String?, round: Int) = core.setLostNotice(lost, round.coerceAtLeast(0).toUInt())

    /** Whether the home offers Lite mode in a notice at its top. */
    fun setLiteOffer(shown: Boolean) = core.setLiteOffer(shown)

    /** Whether the offer of Lite mode was dismissed on this TV, which a layout reset does not undo. */
    fun liteOfferAnswered(): Boolean = core.liteOfferAnswered()

    /** Whether the notice [id] was dismissed with "Don't show this again". */
    fun noticeDismissed(id: String): Boolean = core.noticeDismissed(id)

    fun availableChannels(): List<ChannelInfo> = core.availableChannels()

    /** How many recently opened apps follow the pins in Your apps. */
    fun recentApps(): UInt = core.recentApps()

    /** Whether the home keeps to apps alone. */
    fun appsOnly(): Boolean = core.appsOnly()

    /** Every row the home could show, in order; waits for the core to load, so call it off the main thread. */
    fun homeRows(): List<RowInfo> = core.homeRows()

    /** The groups of apps the person made; waits like [homeRows]. */
    fun appGroups(): List<GroupInfo> = core.appGroups()

    /** Items hidden from every row, by title; waits like [homeRows]. */
    fun hiddenItems(): List<ItemRef> = core.hiddenItems()

    /** Every app and plugin Continue watching draws on, with those left out of it. */
    fun continueSources(): List<SourceInfo> = core.continueSources()

    fun diagnostics(): Diagnostics = core.diagnostics()

    companion object {
        /** The port the phone companion listens on; the pairing page and the README name it. */
        const val COMPANION_PORT = 8787
    }
}
