// LanguageDiff.exe in the repository's main folder (next to README.md): a small launcher.
//
// The app itself is too big to keep in the repository, so it is published on the Releases page. Each time this
// launcher runs it asks GitHub for the latest release (a few seconds at most; skipped when offline). When that is
// newer than the newest version it has, it downloads that release's zip, checks its SHA-256 against the one GitHub
// lists for the file, unpacks it into %LOCALAPPDATA%\LanguageDiff\app\<version>, and starts it. Otherwise it starts
// the version it has straight away. The release built into it (Release.cs, written by build_launcher.ps1, with its
// SHA-256) is the one it fetches when GitHub cannot be asked.
// It never touches the game: it only downloads, unpacks and starts LanguageDiff.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

class Target
{
    public string Version, Url, Page, Sha256;
    public long Size;

    public string Dir { get { return Path.Combine(Launcher.Root, Version); } }
    public string Exe { get { return Path.Combine(Dir, "LanguageDiff", "LanguageDiff.exe"); } }
    public bool Installed { get { return File.Exists(Path.Combine(Dir, ".complete")) && File.Exists(Exe); } }
}

static class Launcher
{
    const string Api = "https://api.github.com/repos/yoonsa-ng/LanguageDiff/releases/latest";

    public static string Root
    {
        get
        {
#if TEST    // test builds only (build_launcher.ps1 -Test): a folder of their own
            if (Environment.GetEnvironmentVariable("LD_LAUNCHER_ROOT") != null)
                return Environment.GetEnvironmentVariable("LD_LAUNCHER_ROOT");
#endif
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LanguageDiff", "app");
        }
    }

    static Version Ver(string s)
    {
        Version v;
        return Version.TryParse((s ?? "").TrimStart('v', 'V'), out v) ? v : new Version(0, 0);
    }

    [STAThread]
    static int Main(string[] args)
    {
        string pass = string.Join(" ", args.Select(a => "\"" + a.Replace("\"", "\\\"") + "\""));
        var built = new Target { Version = Release.Version, Url = Release.Url, Page = Release.Page, Sha256 = Release.Sha256, Size = Release.Size };
        Target have = Newest();
        Target want = built;
        if (have != null && Ver(have.Version) > Ver(want.Version))
            want = have;
        Target latest = Latest();
        if (latest != null && Ver(latest.Version) > Ver(want.Version))
            want = latest;
        if (want.Installed)
            return Start(want, pass);
        // the app is open (in the tray, say): it says so itself; the update waits for the next start
        if (have != null && AppRunning())
            return Start(have, pass);

        Application.EnableVisualStyles();
        var form = new Fetch(want, have != null);
        Application.Run(form);
        if (form.Ok)
        {
            Cleanup(want.Version);
            return Start(want, pass);
        }
        if (have != null)    // the update did not work: the version already here still does
            return Start(have, pass);
        return 1;
    }

    // the app holds this name while it runs (check_single_instance in ld-app)
    static bool AppRunning()
    {
        Mutex m;
        if (!Mutex.TryOpenExisting("Local\\lolchat-overlay", out m))
            return false;
        m.Dispose();
        return true;
    }

    static int Start(Target t, string args)
    {
        Process.Start(new ProcessStartInfo(t.Exe, args) { WorkingDirectory = Path.GetDirectoryName(t.Exe), UseShellExecute = false });
        return 0;
    }

    // the newest version already unpacked here, or null
    static Target Newest()
    {
        if (!Directory.Exists(Root))
            return null;
        return Directory.GetDirectories(Root)
            .Select(d => new Target { Version = Path.GetFileName(d) })
            .Where(t => t.Installed)
            .OrderByDescending(t => Ver(t.Version))
            .FirstOrDefault();
    }

    // the latest release on GitHub, when it can be asked quickly and lists the zip with its SHA-256; else null
    static Target Latest()
    {
        try
        {
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
            string api = Api;
#if TEST    // test builds only: a release list of their own
            api = Environment.GetEnvironmentVariable("LD_LAUNCHER_API") ?? Api;
#endif
            var req = (HttpWebRequest)WebRequest.Create(api);
            req.UserAgent = "LanguageDiff-launcher";
            req.Accept = "application/vnd.github+json";
            req.Timeout = req.ReadWriteTimeout = 4000;
            string body;
            using (var resp = req.GetResponse())
            using (var r = new StreamReader(resp.GetResponseStream()))
                body = r.ReadToEnd();
            var rel = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(body);
            string tag = (string)rel["tag_name"];
            string ver = tag.TrimStart('v', 'V');
            if (Ver(ver) == new Version(0, 0))
                return null;
            foreach (Dictionary<string, object> a in (ArrayList)rel["assets"])
            {
                if ((string)a["name"] != "LanguageDiff-" + ver + ".zip")
                    continue;
                object dg;
                string digest = a.TryGetValue("digest", out dg) ? dg as string : null;
                if (digest == null || !digest.StartsWith("sha256:"))
                    return null;    // nothing to check the download against
                string url = (string)a["browser_download_url"];
                if (!FromGitHub(url))
                    return null;    // only a download from GitHub itself, over HTTPS
                return new Target
                {
                    Version = ver,
                    Url = url,
                    Page = (string)rel["html_url"],
                    Sha256 = digest.Substring(7),
                    Size = Convert.ToInt64(a["size"]),
                };
            }
        }
        catch { }    // offline, slow, or not the answer expected: start what is here
        return null;
    }

    static bool FromGitHub(string url)
    {
        Uri u;
        if (!Uri.TryCreate(url, UriKind.Absolute, out u) || u.Scheme != Uri.UriSchemeHttps)
            return false;
        string h = u.Host.ToLowerInvariant();
        return h == "github.com" || h.EndsWith(".github.com") || h.EndsWith(".githubusercontent.com");
    }

    // unpacks only into dir: a file whose name points outside it stops the unpacking
    static void Unpack(string zip, string dir)
    {
        string root = Path.GetFullPath(dir).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        using (var z = ZipFile.OpenRead(zip))
        {
            foreach (var e in z.Entries)
            {
                string dest = Path.GetFullPath(Path.Combine(root, e.FullName));
                if (!dest.StartsWith(root, StringComparison.OrdinalIgnoreCase))
                    throw new Exception("The download has a file that does not belong in it, so it was not opened.");
                if (e.FullName.EndsWith("/") || e.FullName.EndsWith("\\"))
                {
                    Directory.CreateDirectory(dest);
                    continue;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                e.ExtractToFile(dest, true);
            }
        }
    }

    // older versions this launcher unpacked: only folders under %LOCALAPPDATA%\LanguageDiff\app
    static void Cleanup(string keep)
    {
        foreach (var d in Directory.GetDirectories(Root))
        {
            if (!string.Equals(Path.GetFileName(d), keep, StringComparison.OrdinalIgnoreCase))
            {
                // a copy still running keeps all its files: deleting the folder would leave it only its locked ones
                if (InUse(Path.Combine(d, "LanguageDiff", "LanguageDiff.exe")))
                    continue;
                try { Directory.Delete(d, true); } catch { }    // in use: next time
            }
        }
    }

    // a running program's file cannot be opened for writing
    static bool InUse(string exe)
    {
        if (!File.Exists(exe))
            return false;
        try
        {
            using (File.Open(exe, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
            return false;
        }
        catch { return true; }
    }

    class Fetch : Form
    {
        public bool Ok;
        readonly Target t;
        readonly bool update;
        readonly Label text = new Label { AutoSize = false, Dock = DockStyle.Top, Height = 48 };
        readonly ProgressBar bar = new ProgressBar { Dock = DockStyle.Top, Height = 22, Maximum = 1000 };

        public Fetch(Target target, bool isUpdate)
        {
            t = target;
            update = isUpdate;
            Text = "LanguageDiff " + t.Version;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = false;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(460, 96);
            Padding = new Padding(14);
            Font = SystemFonts.MessageBoxFont;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }
            text.Text = (update ? "Updating to LanguageDiff " : "First start: downloading LanguageDiff ") + t.Version +
                        " from GitHub (about " + (t.Size / 1000000) + " MB)." + (update ? "" : " This happens once.");
            Controls.Add(bar);
            Controls.Add(text);
            Shown += async (s, e) => await Run();
        }

        async Task Run()
        {
            string zip = Path.Combine(Root, t.Version + ".zip.part");
            try
            {
                Directory.CreateDirectory(Root);
                ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
                using (var web = new WebClient())
                {
                    web.DownloadProgressChanged += (s, e) =>
                    {
                        long total = e.TotalBytesToReceive > 0 ? e.TotalBytesToReceive : t.Size;
                        bar.Value = (int)Math.Min(1000, e.BytesReceived * 1000 / Math.Max(1, total));
                    };
                    await web.DownloadFileTaskAsync(new Uri(t.Url), zip);
                }
                text.Text = "Checking and unpacking...";
                bar.Style = ProgressBarStyle.Marquee;
                await Task.Run(() =>
                {
                    string hash;
                    using (var f = File.OpenRead(zip))
                    using (var sha = SHA256.Create())
                        hash = BitConverter.ToString(sha.ComputeHash(f)).Replace("-", "");
                    if (!string.Equals(hash, t.Sha256, StringComparison.OrdinalIgnoreCase))
                        throw new Exception("The download is not the expected file (its SHA-256 does not match), so it was not opened.");
                    if (Directory.Exists(t.Dir))
                        Directory.Delete(t.Dir, true);           // a half-unpacked earlier try
                    Unpack(zip, t.Dir);
                    File.WriteAllText(Path.Combine(t.Dir, ".complete"), t.Sha256);
                });
                Ok = true;
            }
            catch (Exception ex)
            {
                if (!update)    // an update that did not work just starts the version already here
                    MessageBox.Show(this, "LanguageDiff could not be downloaded:\n\n" + ex.Message +
                                    "\n\nYou can also download the zip yourself from\n" + t.Page,
                                    "LanguageDiff", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
            finally
            {
                try { File.Delete(zip); } catch { }
            }
            Close();
        }
    }
}
