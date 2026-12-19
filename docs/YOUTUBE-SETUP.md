# YouTube setup for AvroClip Studio

One-time setup, about 10 minutes, completely free. You create your **own**
Google Cloud project and OAuth client, so uploads go to your channel under
your quota — no shared keys, no third-party server. The app's Publish
screen shows this same guide; this file is the reference copy.

You need: a Google account that owns (or manages) the YouTube channel you
want to publish to. If the account has no channel yet, create one first at
[youtube.com](https://www.youtube.com) (profile icon → Create a channel).

---

## Step 1 — Create a Google Cloud project

1. Go to [console.cloud.google.com](https://console.cloud.google.com) and
   sign in with the Google account that owns your channel.
2. At the top, click the project dropdown → **New Project**.
3. Name it something like `AvroClip Studio` → **Create**.
4. Wait a few seconds, then make sure the new project is selected in the
   top dropdown.

## Step 2 — Enable the YouTube Data API v3

1. In the left menu (☰): **APIs & Services → Library**.
2. Search for **YouTube Data API v3**.
3. Click it → **Enable**.

## Step 3 — Set up the OAuth consent screen

This is the screen Google shows when you connect the app to your channel.

1. Left menu: **APIs & Services → OAuth consent screen**
   (newer consoles call this **Google Auth Platform → Branding**).
2. User type: choose **External** → **Create**.
   ("Internal" only exists for Google Workspace organisations.)
3. Fill in:
   - **App name:** `AvroClip Studio` (any name you like — only you see it)
   - **User support email:** your email
   - **Developer contact email:** your email
4. **Save and Continue** through the Scopes step (you do not need to add
   scopes here; the app requests them at sign-in).
5. **Test users** step: click **Add users** and add **your own Google
   account email** — the one that owns the channel. This is important:
   while the app is in "Testing" status, only listed test users can
   connect.
6. Save. You can leave the publishing status as **Testing** — see the
   quota/verification notes below.

> **Testing-status note:** with the consent screen in Testing, Google
> expires the sign-in token after **7 days**, so roughly once a week the
> app will ask you to reconnect (one click, sign in again). If that gets
> annoying, you can click **Publish app** on the consent screen page to
> move to Production; for a personal project used only by you, Google may
> still show an "unverified app" warning at sign-in — click
> **Advanced → Go to AvroClip Studio (unsafe)** to continue with your own
> account. Only ever do this for a project **you** created.

## Step 4 — Create the OAuth client (Desktop app)

1. Left menu: **APIs & Services → Credentials**
   (or **Google Auth Platform → Clients**).
2. **Create Credentials → OAuth client ID**.
3. Application type: **Desktop app**. Name: `AvroClip Studio PC`.
4. **Create**. A dialog shows your Client ID and Client secret.
5. Click **Download JSON** (the ⬇ icon next to the client in the list if
   you closed the dialog). The file is named like
   `client_secret_1234567890-abc...apps.googleusercontent.com.json`.

Keep this file private — it identifies your project. Do not share it or
commit it to a public repository. (For a desktop app it is not a true
secret the way a server key is, but treat it as personal anyway.)

## Step 5 — Import and connect in AvroClip Studio

1. Open AvroClip Studio → **Publish** screen.
2. Click **Import client_secret.json** and choose the file you downloaded.
3. Click **Connect YouTube**. Your browser opens Google's sign-in:
   - Pick the Google account that owns your channel.
   - If you see "Google hasn't verified this app", that is your own
     project — click **Advanced → Go to … (unsafe)** to continue.
   - Allow the requested permissions (upload videos; view your channel and
     playlists so the app can show your channel name and playlist list).
4. The browser shows "YouTube connected" — close the tab and return to the
   app. Your channel name and handle now appear in the Publish screen.

That's it. You can now queue uploads and schedules. The sign-in token is
stored in Windows Credential Manager on your PC only; **Disconnect** in
the app deletes it.

## Quota notes

- Default quota: **100 uploads per day** for your project. The app shows
  today's usage in the Publish screen. Normal Shorts workflows never get
  near this.
- Since late 2026, videos uploaded through an unverified personal project
  can be **public** — old tutorials claiming uploads are "locked to
  private until Google verifies your app" describe the previous policy.
  If you ever see an upload land as private unexpectedly, check the
  privacy you chose in the app and your project's status in the console.
- Quota resets daily (Pacific Time). If you hit the limit, the app shows
  Google's message and the queue item can be retried the next day.
- Need more? In Google Cloud Console → **APIs & Services → YouTube Data
  API v3 → Quotas** you can request an increase, but for a personal tool
  this is almost never necessary.

## Troubleshooting

| Problem | Fix |
|---|---|
| **"Access blocked: … has not completed the Google verification process"** | Your email is not on the Test users list (Step 3.5), or you signed in with a different Google account than the one you added. Add the exact account email as a test user, then connect again. |
| **"Error 400: redirect_uri_mismatch"** | The OAuth client is not type **Desktop app** (Step 4.3). Delete it and create a Desktop app client, download a fresh JSON, and re-import. |
| **Imported file rejected by the app** | You picked the wrong file. It must be the JSON downloaded from Credentials (it contains `client_id` and `client_secret`), not a service-account key. |
| **"This Google account has no YouTube channel yet"** | Create a channel for that account at youtube.com, then connect again. If you manage a Brand Account channel, sign in with the account that owns/manages it and pick that channel if Google asks. |
| **Sign-in expired / "invalid_grant" / asked to reconnect** | Normal in Testing status (7-day tokens), or you revoked access at [myaccount.google.com/permissions](https://myaccount.google.com/permissions). Click **Disconnect**, then **Connect YouTube** again. |
| **Upload quota reached** | Wait for the daily reset, or check usage in Google Cloud Console → APIs & Services → YouTube Data API v3 → Quotas. |
| **Thumbnail could not be set** | The video itself uploaded fine (the queue item says so). Custom thumbnails need a phone-verified channel: youtube.com → Settings → Channel → Feature eligibility → verify your phone number. |
| **Browser didn't open / sign-in timed out** | The app waits 5 minutes. Click Connect again and finish in the browser; make sure a default browser is set in Windows. |
| **Scheduled video still private after its time** | YouTube publishes at the scheduled time automatically — give it a few minutes and check YouTube Studio. Also confirm your PC clock/timezone were correct when you set the schedule. |

## Removing access

- In the app: **Publish → Disconnect** deletes the stored token from your PC.
- In Google: [myaccount.google.com/permissions](https://myaccount.google.com/permissions)
  → your project → **Remove access**. You can also delete the whole Google
  Cloud project in the console; uploads already published are unaffected.
