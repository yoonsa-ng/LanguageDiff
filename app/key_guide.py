"""Step by step: getting a free translation key (Azure or DeepL), for people who have never made one.

Each step says what to do, has a button that opens the right web page, and a picture when there is one
(app/data/guide/<service>_<step>.png). The last step takes the key and puts it into the settings, then tests it.
The sign-up itself happens on Microsoft's or DeepL's own site, in the user's browser."""
from pathlib import Path

from PySide6.QtCore import Qt, QUrl
from PySide6.QtGui import QDesktopServices, QPixmap
from PySide6.QtWidgets import (QDialog, QFormLayout, QGroupBox, QHBoxLayout, QLabel, QLineEdit, QPushButton,
                               QScrollArea, QVBoxLayout, QWidget)

from .i18n import t

PICTURES = Path(__file__).resolve().parent / "data" / "guide"


def _steps(service):
    """[(title, text, url or None)] for one service."""
    if service == "azure":
        return [
            (t("Make a free Microsoft Azure account"),
             t("Press \"Try Azure for free\" (or \"Pay as you go\") and sign in with a Microsoft account, or make "
               "one. Microsoft may ask for a phone number and a card to check you are a real person. The "
               "Translator's Free F0 plan you pick in the next step costs nothing on either: when its 2,000,000 "
               "characters a month are used up, it stops until the next month. Already have an Azure account? "
               "Skip this step."),
             "https://azure.microsoft.com/free"),
            (t("Create a Translator"),
             t("The button opens the list of Translators: press \"+ Create\" to open the form. Fill it in:\n"
               "• Subscription: the one you have.\n"
               "• Resource group: \"Create new\", any name (for example languagediff).\n"
               "• Region: the one closest to you (for example East US).\n"
               "• Name: any name nobody has used yet (for example languagediff-yourname).\n"
               "• Pricing tier: Free F0.\n"
               "Then press \"Review + create\", and \"Create\"."),
             "https://portal.azure.com/#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub/~/TextTranslation"),
            (t("Copy the key and the region"),
             t("When it says \"Your deployment is complete\", press \"Go to resource\". Open \"Keys and Endpoint\" "
               "(in the menu on the left, under Resource Management). Copy KEY 1, and note the Location/Region "
               "(for example eastus): pick the same one below."),
             None),
        ]
    return [
        (t("Sign up for DeepL's free Developer plan"),
         t("On the API plans, the free one is \"Developer\": press \"Sign up for free\" and make an account. "
           "It gives a one-time 1,000,000 characters; it is not a paid plan."),
         "https://www.deepl.com/en/pro#developer"),
        (t("Copy the key"),
         t("In your DeepL account, open the \"API Keys\" tab and copy the key. Free keys end in :fx."),
         "https://www.deepl.com/your-account/keys"),
    ]


class KeyGuide(QDialog):
    """on_use(key, region): the key (and for Azure its region) to put into the settings."""

    def __init__(self, service, on_use, parent=None):
        super().__init__(parent, Qt.Window)
        self.service, self.on_use = service, on_use
        name = "Microsoft Azure Translator" if service == "azure" else "DeepL"
        self.setWindowTitle(t("Get a free {name} key", name=name))
        self.resize(640, 760)
        v = QVBoxLayout(self)
        intro = QLabel(t("Follow the steps in order. Each button opens the page in your browser; come back here "
                         "for the next step."))
        intro.setWordWrap(True)
        v.addWidget(intro)
        body = QWidget()
        bv = QVBoxLayout(body)
        steps = _steps(service)
        for i, (title, text, url) in enumerate(steps, 1):
            g = QGroupBox(t("Step {n}: {title}", n=i, title=title))
            gv = QVBoxLayout(g)
            lab = QLabel(text)
            lab.setWordWrap(True)
            gv.addWidget(lab)
            pic = PICTURES / f"{service}_{i}.png"
            if pic.exists():
                img = QLabel()
                img.setPixmap(QPixmap(str(pic)).scaledToWidth(560, Qt.SmoothTransformation))
                gv.addWidget(img)
            if url:
                b = QPushButton(t("Open this page"))
                b.clicked.connect(lambda _=False, u=url: QDesktopServices.openUrl(QUrl(u)))
                row = QHBoxLayout()
                row.addWidget(b)
                row.addStretch(1)
                gv.addLayout(row)
            bv.addWidget(g)
        # the last step: paste it here
        g = QGroupBox(t("Step {n}: {title}", n=len(steps) + 1, title=t("Paste it here")))
        f = QFormLayout(g)
        self.key = QLineEdit()
        self.key.setPlaceholderText(t("Paste the key"))
        f.addRow(t("Key:"), self.key)
        self.region = None
        if service == "azure":
            from .azure_regions import RegionBox
            self.region = RegionBox("eastus")
            f.addRow(t("Region:"), self.region)
        use = QPushButton(t("Use this key"))
        use.setDefault(True)
        use.clicked.connect(self._use)
        f.addRow("", use)
        f.addRow(QLabel(t("The key goes into the settings and is tested there. Press Save in the settings to "
                          "keep it.")))
        bv.addWidget(g)
        bv.addStretch(1)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.NoFrame)
        scroll.setWidget(body)
        v.addWidget(scroll, 1)
        row = QHBoxLayout()
        row.addStretch(1)
        close = QPushButton(t("Close"))
        close.clicked.connect(self.close)
        row.addWidget(close)
        v.addLayout(row)

    def _use(self):
        key = self.key.text().strip()
        if not key:
            self.key.setFocus()
            return
        self.on_use(key, self.region.region() if self.region is not None else None)
        self.close()
