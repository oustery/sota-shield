use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeatureCode {
    A1,
    A2,
    A3,
    A4,
    A5,
    B1,
    B2,
    B3,
    B4,
    B5,
    C1,
    C2,
    C3,
    C4,
    C5,
    D1,
    D2,
    D3,
    D4,
    D5,
    E1,
    E2,
    E3,
    E4,
}

impl FeatureCode {
    pub const ALL: [FeatureCode; 24] = [
        FeatureCode::A1,
        FeatureCode::A2,
        FeatureCode::A3,
        FeatureCode::A4,
        FeatureCode::A5,
        FeatureCode::B1,
        FeatureCode::B2,
        FeatureCode::B3,
        FeatureCode::B4,
        FeatureCode::B5,
        FeatureCode::C1,
        FeatureCode::C2,
        FeatureCode::C3,
        FeatureCode::C4,
        FeatureCode::C5,
        FeatureCode::D1,
        FeatureCode::D2,
        FeatureCode::D3,
        FeatureCode::D4,
        FeatureCode::D5,
        FeatureCode::E1,
        FeatureCode::E2,
        FeatureCode::E3,
        FeatureCode::E4,
    ];

    pub fn code(self) -> &'static str {
        match self {
            FeatureCode::A1 => "A1",
            FeatureCode::A2 => "A2",
            FeatureCode::A3 => "A3",
            FeatureCode::A4 => "A4",
            FeatureCode::A5 => "A5",
            FeatureCode::B1 => "B1",
            FeatureCode::B2 => "B2",
            FeatureCode::B3 => "B3",
            FeatureCode::B4 => "B4",
            FeatureCode::B5 => "B5",
            FeatureCode::C1 => "C1",
            FeatureCode::C2 => "C2",
            FeatureCode::C3 => "C3",
            FeatureCode::C4 => "C4",
            FeatureCode::C5 => "C5",
            FeatureCode::D1 => "D1",
            FeatureCode::D2 => "D2",
            FeatureCode::D3 => "D3",
            FeatureCode::D4 => "D4",
            FeatureCode::D5 => "D5",
            FeatureCode::E1 => "E1",
            FeatureCode::E2 => "E2",
            FeatureCode::E3 => "E3",
            FeatureCode::E4 => "E4",
        }
    }

    pub fn category(self) -> Category {
        match self {
            FeatureCode::A1
            | FeatureCode::A2
            | FeatureCode::A3
            | FeatureCode::A4
            | FeatureCode::A5 => Category::Idn,
            FeatureCode::B1
            | FeatureCode::B2
            | FeatureCode::B3
            | FeatureCode::B4
            | FeatureCode::B5 => Category::Sig,
            FeatureCode::C1
            | FeatureCode::C2
            | FeatureCode::C3
            | FeatureCode::C4
            | FeatureCode::C5 => Category::Top,
            FeatureCode::D1
            | FeatureCode::D2
            | FeatureCode::D3
            | FeatureCode::D4
            | FeatureCode::D5 => Category::Mob,
            FeatureCode::E1 | FeatureCode::E2 | FeatureCode::E3 | FeatureCode::E4 => Category::Ext,
        }
    }
}

impl std::fmt::Display for FeatureCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    Idn,
    Sig,
    Top,
    Mob,
    Ext,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Idn,
        Category::Sig,
        Category::Top,
        Category::Mob,
        Category::Ext,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Category::Idn => "IDN",
            Category::Sig => "SIG",
            Category::Top => "TOP",
            Category::Mob => "MOB",
            Category::Ext => "EXT",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryContributions {
    pub idn: f64,
    pub sig: f64,
    pub top: f64,
    pub mob: f64,
    pub ext: f64,
}

impl CategoryContributions {
    pub fn get(self, category: Category) -> f64 {
        match category {
            Category::Idn => self.idn,
            Category::Sig => self.sig,
            Category::Top => self.top,
            Category::Mob => self.mob,
            Category::Ext => self.ext,
        }
    }

    pub fn add(&mut self, category: Category, value: f64) {
        match category {
            Category::Idn => self.idn += value,
            Category::Sig => self.sig += value,
            Category::Top => self.top += value,
            Category::Mob => self.mob += value,
            Category::Ext => self.ext += value,
        }
    }

    pub fn max_merge(&mut self, other: CategoryContributions) {
        self.idn = self.idn.max(other.idn);
        self.sig = self.sig.max(other.sig);
        self.top = self.top.max(other.top);
        self.mob = self.mob.max(other.mob);
        self.ext = self.ext.max(other.ext);
    }

    pub fn positive_categories(&self, threshold: f64) -> Vec<Category> {
        Category::ALL
            .into_iter()
            .filter(|c| self.get(*c) >= threshold)
            .collect()
    }

    pub fn as_pairs(&self) -> [(&'static str, f64); 5] {
        [
            ("IDN", self.idn),
            ("SIG", self.sig),
            ("TOP", self.top),
            ("MOB", self.mob),
            ("EXT", self.ext),
        ]
    }
}

/// One evaluated indicator: direction/strength `a`, quality `q`, and localised parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub code: FeatureCode,
    pub a: f64,
    pub q: f64,
    /// `w_c * u_j * q * a`
    pub contribution: f64,
    pub params: std::collections::BTreeMap<String, String>,
}

impl Evidence {
    pub fn new(code: FeatureCode, a: f64, q: f64, params: &[(&str, String)]) -> Self {
        Self {
            code,
            a: a.clamp(-1.0, 1.0),
            q: q.clamp(0.0, 1.0),
            contribution: 0.0,
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        }
    }

    pub fn neutral(code: FeatureCode) -> Self {
        Self::new(code, 0.0, 0.0, &[])
    }

    pub fn is_active(&self, significant_q: f64) -> bool {
        self.q > significant_q && self.a.abs() > 0.01
    }
}
