"""The Azure region picker: a dropdown of the regions a Translator can be made in, named as the Azure portal
names them. It is editable, so a region missing from the list can still be typed (its code, e.g. eastus)."""
from PySide6.QtWidgets import QComboBox

from .i18n import t

REGIONS = [
    ("eastus", "East US"), ("eastus2", "East US 2"), ("centralus", "Central US"),
    ("northcentralus", "North Central US"), ("southcentralus", "South Central US"),
    ("westcentralus", "West Central US"), ("westus", "West US"), ("westus2", "West US 2"),
    ("westus3", "West US 3"), ("canadacentral", "Canada Central"), ("canadaeast", "Canada East"),
    ("brazilsouth", "Brazil South"), ("northeurope", "North Europe"), ("westeurope", "West Europe"),
    ("uksouth", "UK South"), ("ukwest", "UK West"), ("francecentral", "France Central"),
    ("germanywestcentral", "Germany West Central"), ("switzerlandnorth", "Switzerland North"),
    ("swedencentral", "Sweden Central"), ("norwayeast", "Norway East"), ("polandcentral", "Poland Central"),
    ("italynorth", "Italy North"), ("eastasia", "East Asia"), ("southeastasia", "Southeast Asia"),
    ("japaneast", "Japan East"), ("japanwest", "Japan West"), ("koreacentral", "Korea Central"),
    ("koreasouth", "Korea South"), ("australiaeast", "Australia East"), ("centralindia", "Central India"),
    ("southindia", "South India"), ("westindia", "West India"), ("uaenorth", "UAE North"),
    ("qatarcentral", "Qatar Central"), ("southafricanorth", "South Africa North"),
]


class RegionBox(QComboBox):
    def __init__(self, region="", parent=None):
        super().__init__(parent)
        self.setEditable(True)
        self.setInsertPolicy(QComboBox.NoInsert)
        self.addItem(t("Global (no region)"), "")
        for code, name in REGIONS:
            self.addItem(f"{name} ({code})", code)
        self.set_region(region)

    def set_region(self, region):
        region = (region or "").strip()
        i = self.findData(region.lower().replace(" ", ""))
        if i >= 0:
            self.setCurrentIndex(i)
        else:
            self.setEditText(region)

    def region(self):
        """The region's code: "" for Global; typed text as a code (East US -> eastus)."""
        text = self.currentText().strip()
        i = self.findText(text)
        if i >= 0:
            return self.itemData(i)
        code = text.lower().replace(" ", "")
        named = {name.lower().replace(" ", ""): c for c, name in REGIONS}
        return named.get(code, code)
