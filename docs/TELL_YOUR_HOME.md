# Tell your home

Lounge can call an address in your home whenever something happens on the TV, so an
automation there can act on it: dim the lights when a film starts, bring them back at a
pause, switch the amplifier off when the TV goes to sleep, or run a scene from a button on
the remote.

It is off until you give it an address. Open the phone companion, then More, Tell your home,
and put in the address to call. The TV calls that address and nowhere else, and the address
stays out of backups.

## What is told

| Event | When |
|---|---|
| `playing` | Something starts playing, or what is playing goes on to its next title |
| `paused` | It is paused |
| `stopped` | It ends or is closed |
| `awake` | The TV wakes |
| `asleep` | The TV goes to sleep |
| `screensaver_on` | The screensaver starts |
| `screensaver_off` | The screensaver ends |
| `home` | Lounge's home screen comes to the front |
| `opened` | Something is opened on the TV through Lounge, from the home screen, the phone or a button |
| `kids_on` | Kids mode starts |
| `kids_off` | Kids mode ends |
| `button` | A button on the remote that was given this job is pressed |
| `test` | Send a test was pressed on the phone |

Playing, pausing and ending come from what apps report of their own playback, whichever app
is in front, so an app that reports nothing is not told of. Lounge sees those reports through
its access to notifications, under Settings, Access on the TV; without it none of the three
is told. A change has to last a second and a half before it is told, so skipping through a
film is not told as a pause. When one app's playing gives way to another's, the first is told
as `stopped` and then the second as `playing`. Something that has sat paused all along is
not news when another thing ends.

On a box plugged into a TV, `awake` and `asleep` are the box's own, which the TV's panel
usually follows.

## What a call carries

Each call is a `POST` with a JSON body. Every one says what happened and how the TV stands,
so an automation needs no memory of its own.

```json
{
  "event": "playing",
  "tv": "Living room",
  "awake": true,
  "screensaver": false,
  "kids": false,
  "playback": "playing",
  "title": "A long film",
  "subtitle": null,
  "app": "Jellyfin",
  "package": "org.jellyfin.androidtv"
}
```

| Field | What it holds |
|---|---|
| `event` | One of the names above |
| `tv` | The TV's name, to tell two TVs apart |
| `awake` | Whether the TV is awake |
| `screensaver` | Whether its screensaver is up |
| `kids` | Whether Kids mode is on |
| `playback` | `playing`, `paused` or `stopped` |
| `title`, `subtitle` | What is playing and the line under it, where the app says: an artist for music, often the series for an episode. `null` otherwise |
| `app`, `package` | The app that is playing or paused, by name and by package. A `stopped` call names the app that stopped, and after it both are `null` |
| `opened`, `opened_app`, `opened_package` | With `opened` only: the thing opened, and the app it opens in by its maker's name and by package |
| `button` | With `button` only: the button's name, such as `prog_red` |

A button is named as Android names its key, in lower case, which is the same in every
language. A key Android has no name for is `scan_` and its number. A button works in Kids
mode as well, and its call then says `"kids": true`.

The TV waits five seconds for an answer and does not try a call again. An answer that
points to another address is not followed, and it and any error count as a failure. A call
held up for more than half a minute, as by a TV that went to sleep first, is not sent late.
The phone page says how the last call went.

For an address on your home network use `http`. An `https` address works when its
certificate is one the TV trusts, which one a server signed for itself is not.

## With Home Assistant

The quick way is the blueprint. Import
[lounge-events.yaml](home-assistant/lounge-events.yaml), choose a webhook ID in it, and give
Lounge the address `http://<your Home Assistant>:8123/api/webhook/<that ID>`. The blueprint
asks what to do when something plays, is paused or ends and when the TV wakes or sleeps, and
can keep to the apps you name.

Home Assistant answers a call for any webhook ID the same way, known to it or not. So Send a
test on the phone shows that Home Assistant was reached, and the automation's own trace shows
that the ID is right.

For anything else, write the automation yourself. This one runs a scene from the red
button:

```yaml
alias: Red button on the TV remote
triggers:
  - trigger: webhook
    webhook_id: lounge-7f3k2
    allowed_methods: [POST]
    local_only: true
conditions:
  - condition: template
    value_template: "{{ trigger.json.event == 'button' and trigger.json.button == 'prog_red' }}"
actions:
  - action: scene.turn_on
    target:
      entity_id: scene.film_night
```

And this keeps a sensor that says what the TV is playing, in `configuration.yaml`:

```yaml
template:
  - triggers:
      - trigger: webhook
        webhook_id: lounge-7f3k2
        allowed_methods: [POST]
        local_only: true
    sensor:
      - name: Lounge playback
        state: "{{ trigger.json.playback }}"
        attributes:
          title: "{{ trigger.json.title }}"
          app: "{{ trigger.json.app }}"
          awake: "{{ trigger.json.awake }}"
```

One webhook ID belongs to one automation or one template sensor. To use several, give each
its own ID in Home Assistant and have one of them pass the call on, or keep to one
automation that chooses by `trigger.json.event`.

## With anything else

Node-RED, n8n, Homey, ioBroker and the like all take a webhook: make one there that accepts a
`POST` with JSON and give Lounge its address. A token the receiver wants can go in the
address itself, as in `https://example.org/hook?token=...`.
