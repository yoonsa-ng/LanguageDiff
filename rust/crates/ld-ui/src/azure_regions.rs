use ld_core::i18n::t;

pub const REGIONS: &[(&str, &str)] = &[
    ("eastus", "East US"),
    ("eastus2", "East US 2"),
    ("centralus", "Central US"),
    ("northcentralus", "North Central US"),
    ("southcentralus", "South Central US"),
    ("westcentralus", "West Central US"),
    ("westus", "West US"),
    ("westus2", "West US 2"),
    ("westus3", "West US 3"),
    ("canadacentral", "Canada Central"),
    ("canadaeast", "Canada East"),
    ("brazilsouth", "Brazil South"),
    ("northeurope", "North Europe"),
    ("westeurope", "West Europe"),
    ("uksouth", "UK South"),
    ("ukwest", "UK West"),
    ("francecentral", "France Central"),
    ("germanywestcentral", "Germany West Central"),
    ("switzerlandnorth", "Switzerland North"),
    ("swedencentral", "Sweden Central"),
    ("norwayeast", "Norway East"),
    ("polandcentral", "Poland Central"),
    ("italynorth", "Italy North"),
    ("eastasia", "East Asia"),
    ("southeastasia", "Southeast Asia"),
    ("japaneast", "Japan East"),
    ("japanwest", "Japan West"),
    ("koreacentral", "Korea Central"),
    ("koreasouth", "Korea South"),
    ("australiaeast", "Australia East"),
    ("centralindia", "Central India"),
    ("southindia", "South India"),
    ("westindia", "West India"),
    ("uaenorth", "UAE North"),
    ("qatarcentral", "Qatar Central"),
    ("southafricanorth", "South Africa North"),
];

pub fn normalize_region(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == t("Global (no region)") {
        return String::new();
    }
    let low_nospace = trimmed.to_lowercase().replace(' ', "");
    for &(code, name) in REGIONS {
        if low_nospace == code || low_nospace == name.to_lowercase().replace(' ', "") {
            return code.to_string();
        }
        let label = format!("{name} ({code})").to_lowercase().replace(' ', "");
        if low_nospace == label {
            return code.to_string();
        }
    }
    low_nospace
}

pub fn display_label(code: &str) -> String {
    let norm = normalize_region(code);
    if norm.is_empty() {
        return t("Global (no region)");
    }
    for &(c, name) in REGIONS {
        if c == norm {
            return format!("{name} ({c})");
        }
    }
    norm
}
