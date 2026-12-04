"""'Report a problem' window: the user describes the problem and presses Send; the report goes to the developer
through the relay (no email account needed). If sending fails, the report can be saved and emailed instead."""
import threading

from PySide6.QtCore import Qt, QTimer, QUrl, Signal
from PySide6.QtGui import QDesktopServices
from PySide6.QtWidgets import (QCheckBox, QDialog, QHBoxLayout, QLabel, QLineEdit, QMessageBox, QPlainTextEdit,
                               QPushButton, QVBoxLayout)

from . import bugreport
from .i18n import t
from .version import SUPPORT, report_subject


class ReportWindow(QDialog):
    _done = Signal(str)      # "" = sent, else the reason it failed

    def __init__(self, cfg, log=None):
        super().__init__(None, Qt.Window)
        self.cfg, self.log = cfg, log
        self.setWindowTitle(t("Report a problem"))
        self.setMinimumWidth(520)
        v = QVBoxLayout(self)
        intro = QLabel(t("Tell the developer what went wrong. The report is sent straight from the app: "
                         "no email account needed."))
        intro.setWordWrap(True)
        v.addWidget(intro)
        self.message = QPlainTextEdit()
        self.message.setPlaceholderText(t("What happened, and roughly when? For example: the overlay disappeared "
                                          "after I pressed Alt+Tab."))
        self.message.setMinimumHeight(130)
        v.addWidget(self.message)
        self.contact = QLineEdit()
        self.contact.setPlaceholderText(t("Your email (optional: only if you want a reply)"))
        v.addWidget(self.contact)
        self.include_log = QCheckBox(t("Include the app's log and settings (recommended)"))
        self.include_log.setChecked(True)
        v.addWidget(self.include_log)
        note = QLabel(t("The log contains chat lines the app read from your games. Your API keys are never "
                        "included. Your Windows version and screen size are always sent."))
        note.setWordWrap(True)
        note.setStyleSheet("color: palette(mid);")
        v.addWidget(note)
        self.status = QLabel()
        self.status.setWordWrap(True)
        v.addWidget(self.status)
        row = QHBoxLayout()
        self.save_btn = QPushButton(t("Save to Desktop instead…"))
        self.save_btn.clicked.connect(self._save_instead)
        row.addWidget(self.save_btn)
        row.addStretch(1)
        self.send_btn = QPushButton(t("Send"))
        self.send_btn.setDefault(True)
        self.send_btn.clicked.connect(self._send)
        row.addWidget(self.send_btn)
        cancel = QPushButton(t("Cancel"))
        cancel.clicked.connect(self.reject)
        row.addWidget(cancel)
        v.addLayout(row)
        self._done.connect(self._on_done)

    def _send(self):
        msg = self.message.toPlainText().strip()
        if len(msg) < 3:
            self.status.setStyleSheet("color: #d9534f;")
            self.status.setText(t("Please describe the problem first."))
            return
        contact = self.contact.text().strip()
        if contact and ("@" not in contact or " " in contact):
            self.status.setStyleSheet("color: #d9534f;")
            self.status.setText(t("That email address doesn't look right (or leave it empty)."))
            return
        self.send_btn.setEnabled(False)
        self.status.setStyleSheet("")
        self.status.setText(t("Sending…"))
        include = self.include_log.isChecked()

        def run():
            try:
                bugreport.send(self.cfg, msg, contact, include)
                self._done.emit("")
            except Exception as e:
                if self.log:
                    self.log.warning("bug report not sent: %s", e)
                self._done.emit(str(e) or e.__class__.__name__)
        threading.Thread(target=run, daemon=True).start()

    def _on_done(self, err):
        if not err:
            self.status.setStyleSheet("color: #2e8b57;")
            self.status.setText(t("Sent. Thank you!"))
            QTimer.singleShot(1500, self.accept)
            return
        self.send_btn.setEnabled(True)
        self.status.setStyleSheet("color: #d9534f;")
        self.status.setText(t("Could not send the report ({err}). Try again later, or save it to your Desktop and "
                              "email it to {who}.", err=err, who=SUPPORT))

    def _save_instead(self):
        try:
            path = bugreport.make(self.cfg)
        except Exception as e:
            QMessageBox.warning(self, t("Report a problem"), t("Could not create the report: {err}", err=e))
            return
        bugreport.show_in_explorer(path)
        box = QMessageBox(QMessageBox.Information, t("Report a problem"), t(
            "A report was saved on your Desktop:\n{name}\n\nEmail this file to {who} with a few words about what "
            "went wrong and roughly when. \"Write the email\" opens your mail program with the address and "
            "subject filled in: attach the file yourself.\n\nThe report holds the app's log (including chat "
            "lines it read), your settings without your API keys, and your Windows version and screen size.",
            name=path.name, who=SUPPORT), parent=self)
        box.setTextInteractionFlags(Qt.TextSelectableByMouse)
        write = box.addButton(t("Write the email"), QMessageBox.AcceptRole)
        box.addButton(t("Close"), QMessageBox.RejectRole)
        box.exec()
        if box.clickedButton() is write:
            from urllib.parse import quote
            body = (self.message.toPlainText().strip() or t("What went wrong, and roughly when:")) + "\n\n\n" + t(
                "(Please attach {name} from your Desktop.)", name=path.name)
            QDesktopServices.openUrl(QUrl(f"mailto:{SUPPORT}?subject={quote(report_subject())}&body={quote(body)}"))
