"""App name and version (in bug report subjects, file names and info.txt, so reports for different apps and
versions can be told apart) and where users send bug reports."""
APP_NAME = "LanguageDiff"
APP_ID = "LanguageDiff"      # file names
VERSION = "0.3.2.13"
SUPPORT = "bugreport@yoonsa.ng"                      # shown when sending in the app fails
REPORT_URL = "https://report.yoonsa.ng/v1/report"     # report_relay/ (Cloudflare Worker)


def report_subject():
    return f"[{APP_NAME} {VERSION}] Bug report"
