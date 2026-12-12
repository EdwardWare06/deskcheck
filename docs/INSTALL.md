# Installing Deskcheck

Deskcheck is one app with two sides: instructors write and host exams, and students take them in a locked-down code editor. Nothing runs on a server and there are no accounts. Your exams and your students' work stay on your computer.

## 1. Download

On the release page you were sent, scroll to **Assets** and download the file for your computer:

- **Mac** (Apple Silicon or Intel, macOS 12 or later): `Deskcheck_…_universal.dmg`
- **Windows**: `Deskcheck_…_x64-setup.exe`
- **Linux** (x64): `Deskcheck_…_amd64.deb` on Ubuntu, Debian, Linux Mint and similar; `Deskcheck_…_amd64.AppImage` on other distributions. See [Installing on Linux](#installing-on-linux).

Ignore the other files.

**Updates.** Once installed, Deskcheck checks for a new version when it starts and offers to update and restart. It never does this during an exam, and you can choose **Later**.

## 2. Install on a Mac

1. Open the downloaded `.dmg`. A window appears with the Deskcheck icon and an Applications folder.
2. Drag **Deskcheck** onto **Applications**.
3. Eject the disk image (the eject button next to it in the Finder sidebar) and delete the `.dmg` if you like.

## 3. Open it the first time

Deskcheck isn't signed with an Apple developer certificate yet, so macOS blocks it the first time. You only have to do this once.

**macOS 15 (Sequoia) and later:**

1. Open **Applications** and double-click **Deskcheck**. macOS says it could not verify that Deskcheck is free of malware. Click **Done**.
2. Open **System Settings → Privacy & Security** and scroll down to the **Security** section. It says that Deskcheck was blocked. Click **Open Anyway**. (The button is only there for about an hour after step 1. If it's gone, repeat step 1.)
3. Enter your login password (or use Touch ID), then click **Open Anyway** once more.

**macOS 12 to 14:** in Applications, Control-click (or right-click) **Deskcheck**, choose **Open**, then click **Open** in the dialog.

After that, Deskcheck opens normally.

If macOS instead says Deskcheck "is damaged and can't be opened", that's the same security check, worded differently. Open the Terminal app, paste this line, press Return, and open Deskcheck again:

```sh
xattr -dr com.apple.quarantine /Applications/Deskcheck.app
```

**Permissions.** When you host an exam, macOS may ask whether Deskcheck can find devices on your local network, and, if the firewall is on, whether it can accept incoming connections. Click **Allow** for both; that's how students' computers reach yours.

## 4. A first look

1. When Deskcheck opens, choose **I'm teaching**.
2. A sample exam is already in your library under **Exams**. Open it to see how questions are written; changes save as you type.
3. Click **Preview as student** to take it the way a student would. Preview doesn't lock your computer. When you submit, you see the score and the activity a proctor would have seen.
4. To see the student side of the app, use **Switch to student** at the bottom of the sidebar, then **Try a practice exam**. If you tick **Lock this computer while I practice**, the exam fills the screen and switching apps is turned off until you submit, as in a real exam. Switch back to the instructor side from the student home screen.

## 5. Trying a live exam

A live exam needs a second computer for the student: another Mac or a Windows PC with Deskcheck installed, on the **same network** as yours.

1. On your computer, open an exam and click **Host**. You get a waiting room with a join code.
2. On the student's computer, choose **I'm taking an exam** and enter the code.
3. Start the exam from your dashboard and watch the student's progress live.

Some campus and guest Wi-Fi networks don't let computers talk to each other. If the student's computer can't find your exam, try a home network or a phone's hotspot with both computers on it.

During an exam the student's computer is locked to Deskcheck. They can still finish if the connection drops: their work is saved on their computer and sent to yours when it's back.

## Installing on Linux

Deskcheck is built for x64 Linux with a desktop (GNOME, KDE Plasma, Xfce, Cinnamon and others).

**`.deb` (Ubuntu 22.04 or later, Debian 12 or later, Linux Mint 21 or later).** In a terminal, in the folder you downloaded it to:

```sh
sudo apt install ./Deskcheck_*_amd64.deb
```

Deskcheck then appears with your other apps. To remove it: `sudo apt remove deskcheck`. Updates to a `.deb` install ask for your password, like any system package.

**AppImage (other distributions).** Make it executable and run it:

```sh
chmod +x Deskcheck_*_amd64.AppImage
./Deskcheck_*_amd64.AppImage
```

If it doesn't start and mentions FUSE, install `libfuse2` (on Ubuntu 24.04 and later, `libfuse2t64`). Keep the AppImage where it is: updates replace that file.

**Lockdown on Linux is weaker than on a Mac or Windows PC.** Deskcheck fills the screen and records whenever the student leaves the exam, but it can't stop them switching to another app, and it can't hide the exam from screenshots. How much it can record depends on the desktop session:

- **X11** sessions: it also records which app the student switched to, and whether they typed or clicked there.
- **Wayland** sessions (the default on recent Ubuntu, Fedora and Debian): it records only that the student left the exam and for how long.

To get the X11 behavior on Ubuntu, choose **Ubuntu on Xorg** from the gear icon on the login screen before logging in. What Deskcheck couldn't do on a student's computer appears in that student's activity on your dashboard, so you can see who was on Linux and what was recorded.

## Running code (optional)

Students' code runs on your computer, in Docker, when they press Run on a code question, and when you press Run tests while grading. Without Docker, everything else works and Run tells students it isn't available.

1. Install Docker Desktop from docker.com (choose Apple chip or Intel chip to match your Mac) and open it once.
2. Leave it running when you host an exam. If it isn't running, the dialog that opens the waiting room tells you.

The first time an exam uses a language, Deskcheck downloads that language's compiler, which can take a few minutes; hosting starts this download in the background. Student code runs with no network access and limited memory and time.

## Where your data is

Everything is kept on your Mac, in:

```
~/Library/Application Support/edu.deskcheck.app/
```

(In Finder: **Go → Go to Folder…** and paste that path.)

- `exams/` holds your exams, one `.deskcheck.toml` file each.
- `sessions/` holds every exam you've hosted: the results, each student's answers and activity, and messages.

Students' work goes directly from their computer to yours over the local network. It isn't uploaded anywhere else, and Deskcheck has no server or account that could see it. Removing the app (drag it from Applications to the Trash) leaves this folder in place; delete the folder too if you want the data gone.
