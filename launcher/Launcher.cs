// LanguageDiff.exe in the repository's main folder (next to README.md): a small launcher.
//
// The app itself (~180 MB with its own Python, OCR models and Qt) is too big to keep in the repository, so it is
// published on the Releases page. The first time this launcher runs it downloads that release's zip, checks its
// SHA-256 against the one built in here (Release.cs, written by build_launcher.ps1), unpacks it into
// %LOCALAPPDATA%\LanguageDiff\app\<version>, and starts it. After that it starts the app straight away.
// It never touches the game: it only downloads, unpacks and starts LanguageDiff.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Threading.Tasks;
using System.Windows.Forms;

static class Launcher
{
    static string Root
    {
        get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LanguageDiff", "app"); }
    }

    static string Dir { get { return Path.Combine(Root, Release.Version); } }
    static string Exe { get { return Path.Combine(Dir, "LanguageDiff", "LanguageDiff.exe"); } }
    static string Done { get { return Path.Combine(Dir, ".complete"); } }

    [STAThread]
    static int Main(string[] args)
    {
        string pass = string.Join(" ", args.Select(a => "\"" + a.Replace("\"", "\\\"") + "\""));
        if (File.Exists(Done) && File.Exists(Exe))
            return Start(pass);
        Application.EnableVisualStyles();
        var form = new Fetch();
        Application.Run(form);
        if (!form.Ok)
            return 1;
        Cleanup();
        return Start(pass);
    }

    static int Start(string args)
    {
        Process.Start(new ProcessStartInfo(Exe, args) { WorkingDirectory = Path.GetDirectoryName(Exe), UseShellExecute = false });
        return 0;
    }

    // older versions this launcher unpacked: only folders under %LOCALAPPDATA%\LanguageDiff\app
    static void Cleanup()
    {
        foreach (var d in Directory.GetDirectories(Root))
        {
            if (!string.Equals(Path.GetFileName(d), Release.Version, StringComparison.OrdinalIgnoreCase))
            {
                try { Directory.Delete(d, true); } catch { }    // still running, or in use: next time
            }
        }
    }

    class Fetch : Form
    {
        public bool Ok;
        readonly Label text = new Label { AutoSize = false, Dock = DockStyle.Top, Height = 48 };
        readonly ProgressBar bar = new ProgressBar { Dock = DockStyle.Top, Height = 22, Maximum = 1000 };

        public Fetch()
        {
            Text = "LanguageDiff " + Release.Version;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = false;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(460, 96);
            Padding = new Padding(14);
            Font = SystemFonts.MessageBoxFont;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }
            text.Text = "First start: downloading LanguageDiff " + Release.Version + " from GitHub (about " +
                        (Release.Size / 1000000) + " MB). This happens once.";
            Controls.Add(bar);
            Controls.Add(text);
            Shown += async (s, e) => await Run();
        }

        async Task Run()
        {
            string zip = Path.Combine(Root, Release.Version + ".zip.part");
            try
            {
                Directory.CreateDirectory(Root);
                ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
                using (var web = new WebClient())
                {
                    web.DownloadProgressChanged += (s, e) =>
                    {
                        long total = e.TotalBytesToReceive > 0 ? e.TotalBytesToReceive : Release.Size;
                        bar.Value = (int)Math.Min(1000, e.BytesReceived * 1000 / Math.Max(1, total));
                    };
                    await web.DownloadFileTaskAsync(new Uri(Release.Url), zip);
                }
                text.Text = "Checking and unpacking...";
                bar.Style = ProgressBarStyle.Marquee;
                await Task.Run(() =>
                {
                    string hash;
                    using (var f = File.OpenRead(zip))
                    using (var sha = SHA256.Create())
                        hash = BitConverter.ToString(sha.ComputeHash(f)).Replace("-", "");
                    if (!string.Equals(hash, Release.Sha256, StringComparison.OrdinalIgnoreCase))
                        throw new Exception("The download is not the expected file (its SHA-256 does not match), so it was not opened.");
                    if (Directory.Exists(Dir))
                        Directory.Delete(Dir, true);           // a half-unpacked earlier try
                    ZipFile.ExtractToDirectory(zip, Dir);
                    File.WriteAllText(Done, Release.Sha256);
                });
                Ok = true;
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, "LanguageDiff could not be downloaded:\n\n" + ex.Message +
                                "\n\nYou can also download the zip yourself from\n" + Release.Page,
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
