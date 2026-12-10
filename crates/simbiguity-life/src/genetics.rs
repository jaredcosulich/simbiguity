//! Mendelian inheritance across unlinked loci: dominant, recessive, and
//! incompletely dominant genes, exact rational Punnett-square expectations, and
//! PCG32-seeded offspring draws.

use alloc::string::String;
use alloc::vec::Vec;

use simbiguity_core::Rng;

use crate::error::LifeError;
pub use crate::rational::Rational;

/// Maximum number of unlinked loci supported in an exact Punnett square (`4^4 = 256` cells).
pub const MAX_LOCI: usize = 4;

/// A single allele at a diploid locus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Allele {
    /// Primary / dominant allele (written uppercase, e.g. `A`, `R`, `B`).
    Dominant,
    /// Alternative / recessive allele (written lowercase, e.g. `a`, `r`, `b`).
    Recessive,
}

impl Allele {
    /// Returns the character symbol for this allele in `gene`.
    pub fn symbol(self, gene: &Gene) -> char {
        match self {
            Allele::Dominant => gene.dominant_symbol,
            Allele::Recessive => gene.recessive_symbol,
        }
    }
}

/// How the two alleles at a locus combine to express an observable phenotype.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dominance {
    /// Complete Mendelian dominance: `AA` and `Aa` share the dominant phenotype;
    /// only `aa` expresses the recessive phenotype (3:1 in an `Aa × Aa` F2 cross).
    Complete,
    /// Incomplete dominance (e.g. pink snapdragons or Conservatory breeding
    /// vines): `AA`, `Aa`, and `aa` express three distinct phenotypes (1:2:1 in
    /// an `Aa × Aa` F2 cross).
    Incomplete,
}

/// Observable trait expression at a single gene locus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TraitExpression {
    /// Homozygous dominant (`AA`), or heterozygous (`Aa`) under [`Dominance::Complete`].
    Dominant,
    /// Heterozygous (`Aa`) under [`Dominance::Incomplete`].
    Intermediate,
    /// Homozygous recessive (`aa`).
    Recessive,
}

/// Definition of one Mendelian gene locus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gene {
    /// Human-readable trait name (e.g. `"seed shape"` or `"bloom colour"`).
    pub name: &'static str,
    /// Uppercase symbol for [`Allele::Dominant`] (e.g. `'R'`).
    pub dominant_symbol: char,
    /// Lowercase symbol for [`Allele::Recessive`] (e.g. `'r'`).
    pub recessive_symbol: char,
    /// Dominance rule for heterozygotes.
    pub dominance: Dominance,
    /// Phenotype label for [`TraitExpression::Dominant`].
    pub dominant_label: &'static str,
    /// Phenotype label for [`TraitExpression::Intermediate`].
    pub intermediate_label: &'static str,
    /// Phenotype label for [`TraitExpression::Recessive`].
    pub recessive_label: &'static str,
}

impl Gene {
    /// Defines a completely dominant gene (`AA` and `Aa` show `dominant_label`;
    /// `aa` shows `recessive_label`).
    pub const fn complete(
        name: &'static str,
        dominant_symbol: char,
        recessive_symbol: char,
        dominant_label: &'static str,
        recessive_label: &'static str,
    ) -> Self {
        Self {
            name,
            dominant_symbol,
            recessive_symbol,
            dominance: Dominance::Complete,
            dominant_label,
            intermediate_label: dominant_label,
            recessive_label,
        }
    }

    /// Defines an incompletely dominant gene (`AA` shows `dominant_label`,
    /// `Aa` shows `intermediate_label`, `aa` shows `recessive_label`).
    pub const fn incomplete(
        name: &'static str,
        dominant_symbol: char,
        recessive_symbol: char,
        dominant_label: &'static str,
        intermediate_label: &'static str,
        recessive_label: &'static str,
    ) -> Self {
        Self {
            name,
            dominant_symbol,
            recessive_symbol,
            dominance: Dominance::Incomplete,
            dominant_label,
            intermediate_label,
            recessive_label,
        }
    }

    /// Mendel's pea seed-shape locus (`R` round dominant over `r` wrinkled).
    pub const fn mendel_seed_shape() -> Self {
        Self::complete("seed shape", 'R', 'r', "round", "wrinkled")
    }

    /// Mendel's pea cotyledon-colour locus (`Y` yellow dominant over `y` green).
    pub const fn mendel_seed_colour() -> Self {
        Self::complete("seed colour", 'Y', 'y', "yellow", "green")
    }

    /// Conservatory breeding-vine petal pigment locus with incomplete dominance:
    /// `BB` crimson, `Bb` violet-pink, and recessive `bb` cerulean blue.
    pub const fn conservatory_bloom() -> Self {
        Self::incomplete(
            "bloom colour",
            'B',
            'b',
            "crimson",
            "violet-pink",
            "cerulean blue",
        )
    }

    /// Snapdragons (*Antirrhinum*) flower colour locus (`R` red, `Rr` pink, `rr` white).
    pub const fn snapdragon_flower() -> Self {
        Self::incomplete("flower colour", 'R', 'r', "red", "pink", "white")
    }

    /// Evaluates the single-locus [`TraitExpression`] of diploid pair `(a, b)`.
    pub fn express(&self, a: Allele, b: Allele) -> TraitExpression {
        match (a, b, self.dominance) {
            (Allele::Dominant, Allele::Dominant, _) => TraitExpression::Dominant,
            (Allele::Recessive, Allele::Recessive, _) => TraitExpression::Recessive,
            (_, _, Dominance::Complete) => TraitExpression::Dominant,
            (_, _, Dominance::Incomplete) => TraitExpression::Intermediate,
        }
    }

    /// Returns the human-readable label for `expr`.
    pub fn label_for(&self, expr: TraitExpression) -> &'static str {
        match expr {
            TraitExpression::Dominant => self.dominant_label,
            TraitExpression::Intermediate => self.intermediate_label,
            TraitExpression::Recessive => self.recessive_label,
        }
    }
}

/// Canonical diploid genotype across `1..=MAX_LOCI` unlinked Mendelian loci.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Genotype {
    /// Diploid allele pairs `(first, second)` per locus, ordered with
    /// [`Allele::Dominant`] before [`Allele::Recessive`] so `Aa` and `aA` match.
    pub loci: Vec<(Allele, Allele)>,
}

impl Genotype {
    /// Creates a canonicalized genotype from `loci` (`1..=MAX_LOCI` pairs).
    pub fn new(mut loci: Vec<(Allele, Allele)>) -> Result<Genotype, LifeError> {
        if loci.is_empty() || loci.len() > MAX_LOCI {
            return Err(LifeError::InvalidParameter("genotype loci count"));
        }
        for pair in &mut loci {
            if pair.0 > pair.1 {
                *pair = (pair.1, pair.0);
            }
        }
        Ok(Genotype { loci })
    }

    /// Creates a single-locus (monohybrid) genotype from two alleles.
    pub fn monohybrid(a: Allele, b: Allele) -> Genotype {
        let pair = if a <= b { (a, b) } else { (b, a) };
        Genotype {
            loci: alloc::vec![pair],
        }
    }

    /// Parses an even-length ASCII allele string such as `"Aa"`, `"rr"`, or
    /// `"AaBb"` where uppercase letters denote [`Allele::Dominant`] and
    /// lowercase letters denote [`Allele::Recessive`].
    pub fn from_symbols(symbols: &str) -> Result<Genotype, LifeError> {
        let bytes = symbols.trim().as_bytes();
        if bytes.is_empty() || bytes.len() % 2 != 0 || bytes.len() / 2 > MAX_LOCI {
            return Err(LifeError::InvalidParameter("genotype symbols"));
        }
        let mut loci = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.chunks_exact(2) {
            let a = parse_allele_byte(chunk[0])?;
            let b = parse_allele_byte(chunk[1])?;
            loci.push((a, b));
        }
        Self::new(loci)
    }

    /// Number of gene loci in this genotype.
    pub fn loci_count(&self) -> usize {
        self.loci.len()
    }

    /// Computes the observable [`Phenotype`] under `genes` (one [`Gene`] per locus).
    pub fn phenotype(&self, genes: &[Gene]) -> Result<Phenotype, LifeError> {
        if genes.len() != self.loci.len() {
            return Err(LifeError::InvalidParameter("genes length mismatch"));
        }
        let mut traits = Vec::with_capacity(self.loci.len());
        for (&(a, b), gene) in self.loci.iter().zip(genes.iter()) {
            traits.push(gene.express(a, b));
        }
        Ok(Phenotype { traits })
    }

    /// Formats the genotype using the allele symbols from `genes` (e.g. `"Bb"` or `"RrYy"`).
    pub fn format_symbols(&self, genes: &[Gene]) -> String {
        let mut out = String::with_capacity(self.loci.len() * 2);
        for (idx, &(a, b)) in self.loci.iter().enumerate() {
            if let Some(g) = genes.get(idx) {
                out.push(a.symbol(g));
                out.push(b.symbol(g));
            } else {
                out.push(if a == Allele::Dominant { 'A' } else { 'a' });
                out.push(if b == Allele::Dominant { 'A' } else { 'a' });
            }
        }
        out
    }

    /// Enumerates all `2^L` haploid gametes produced by independent assortment
    /// of this parent's loci.
    pub fn gametes(&self) -> Vec<Vec<Allele>> {
        let l = self.loci.len();
        let total = 1usize << l;
        let mut out = Vec::with_capacity(total);
        for mask in 0..total {
            let mut gamete = Vec::with_capacity(l);
            for (locus_idx, &(first, second)) in self.loci.iter().enumerate() {
                let bit = (mask >> (l - 1 - locus_idx)) & 1;
                gamete.push(if bit == 0 { first } else { second });
            }
            out.push(gamete);
        }
        out
    }
}

fn parse_allele_byte(b: u8) -> Result<Allele, LifeError> {
    if b.is_ascii_uppercase() {
        Ok(Allele::Dominant)
    } else if b.is_ascii_lowercase() {
        Ok(Allele::Recessive)
    } else {
        Err(LifeError::InvalidParameter(
            "allele symbol must be ASCII letter",
        ))
    }
}

/// Multi-locus observable phenotype produced by evaluating a [`Genotype`] against [`Gene`]s.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Phenotype {
    /// Expression at each locus in order.
    pub traits: Vec<TraitExpression>,
}

impl Phenotype {
    /// Formats a human-readable phenotype description using `genes` (e.g.
    /// `"round · yellow"` or `"cerulean blue"`).
    pub fn label(&self, genes: &[Gene]) -> String {
        let mut out = String::new();
        for (idx, &expr) in self.traits.iter().enumerate() {
            if idx > 0 {
                out.push_str(" · ");
            }
            if let Some(g) = genes.get(idx) {
                out.push_str(g.label_for(expr));
            }
        }
        out
    }
}

/// Complete `2^L × 2^L` Punnett square for a cross of two parents across `L` unlinked loci.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PunnettSquare {
    /// The `2^L` gametes contributed by Parent A (rows).
    pub maternal_gametes: Vec<Vec<Allele>>,
    /// The `2^L` gametes contributed by Parent B (columns).
    pub paternal_gametes: Vec<Vec<Allele>>,
    /// Row-major `2^L × 2^L` grid of resulting child [`Genotype`]s.
    pub grid: Vec<Vec<Genotype>>,
}

impl PunnettSquare {
    /// Total number of equally probable cells in the Punnett square (`4^L`).
    pub fn cell_count(&self) -> u64 {
        let r = self.maternal_gametes.len() as u64;
        let c = self.paternal_gametes.len() as u64;
        r * c
    }
}

/// Enumerates the exact `2^L × 2^L` [`PunnettSquare`] for crossing `parent_a` and `parent_b`.
pub fn cross(parent_a: &Genotype, parent_b: &Genotype) -> Result<PunnettSquare, LifeError> {
    if parent_a.loci.is_empty()
        || parent_a.loci.len() != parent_b.loci.len()
        || parent_a.loci.len() > MAX_LOCI
    {
        return Err(LifeError::InvalidParameter("parent loci mismatch"));
    }
    let maternal_gametes = parent_a.gametes();
    let paternal_gametes = parent_b.gametes();
    let mut grid = Vec::with_capacity(maternal_gametes.len());

    for mg in &maternal_gametes {
        let mut row = Vec::with_capacity(paternal_gametes.len());
        for pg in &paternal_gametes {
            let pairs: Vec<(Allele, Allele)> = mg.iter().copied().zip(pg.iter().copied()).collect();
            row.push(Genotype::new(pairs)?);
        }
        grid.push(row);
    }

    Ok(PunnettSquare {
        maternal_gametes,
        paternal_gametes,
        grid,
    })
}

/// Computes exact rational phenotype ratios by enumerating the full Punnett square
/// for `parent_a × parent_b` under `genes`, with no random sampling.
///
/// The returned rationals keep the raw Punnett denominator `4^L` (so `Aa × Aa`
/// yields `3/4` and `1/4`, and `AaBb × AaBb` yields `9/16, 3/16, 3/16, 1/16`),
/// ordered by first appearance in the Punnett square.
pub fn expected_ratios(
    parent_a: &Genotype,
    parent_b: &Genotype,
    genes: &[Gene],
) -> Result<Vec<(Phenotype, Rational)>, LifeError> {
    if genes.len() != parent_a.loci.len() {
        return Err(LifeError::InvalidParameter("genes length mismatch"));
    }
    let square = cross(parent_a, parent_b)?;
    let total = square.cell_count();
    let mut counts: Vec<(Phenotype, u64)> = Vec::new();

    for row in &square.grid {
        for child in row {
            let pheno = child.phenotype(genes)?;
            if let Some(entry) = counts.iter_mut().find(|(p, _)| *p == pheno) {
                entry.1 += 1;
            } else {
                counts.push((pheno, 1));
            }
        }
    }

    Ok(counts
        .into_iter()
        .map(|(p, num)| (p, Rational::raw(num, total)))
        .collect())
}

/// Computes exact rational genotype ratios by enumerating the full Punnett square
/// for `parent_a × parent_b`.
pub fn expected_genotype_ratios(
    parent_a: &Genotype,
    parent_b: &Genotype,
) -> Result<Vec<(Genotype, Rational)>, LifeError> {
    let square = cross(parent_a, parent_b)?;
    let total = square.cell_count();
    let mut counts: Vec<(Genotype, u64)> = Vec::new();

    for row in &square.grid {
        for child in row {
            if let Some(entry) = counts.iter_mut().find(|(g, _)| g == child) {
                entry.1 += 1;
            } else {
                counts.push((child.clone(), 1));
            }
        }
    }

    Ok(counts
        .into_iter()
        .map(|(g, num)| (g, Rational::raw(num, total)))
        .collect())
}

/// Draws `n` offspring genotypes from crossing `parent_a × parent_b` using a
/// deterministic [`Rng`] seeded with `seed`.
pub fn offspring(
    parent_a: &Genotype,
    parent_b: &Genotype,
    seed: u64,
    n: usize,
) -> Result<Vec<Genotype>, LifeError> {
    let mut rng = Rng::new(seed);
    offspring_with_rng(parent_a, parent_b, &mut rng, n)
}

/// Draws `n` offspring genotypes from crossing `parent_a × parent_b` using an
/// existing [`Rng`].
pub fn offspring_with_rng(
    parent_a: &Genotype,
    parent_b: &Genotype,
    rng: &mut Rng,
    n: usize,
) -> Result<Vec<Genotype>, LifeError> {
    if parent_a.loci.is_empty()
        || parent_a.loci.len() != parent_b.loci.len()
        || parent_a.loci.len() > MAX_LOCI
    {
        return Err(LifeError::InvalidParameter("parent loci mismatch"));
    }
    let loci_len = parent_a.loci.len();
    let mut children = Vec::with_capacity(n);

    for _ in 0..n {
        let mut child_loci = Vec::with_capacity(loci_len);
        for (&(a0, a1), &(b0, b1)) in parent_a.loci.iter().zip(parent_b.loci.iter()) {
            let from_a = if rng.chance(0.5) { a0 } else { a1 };
            let from_b = if rng.chance(0.5) { b0 } else { b1 };
            let pair = if from_a <= from_b {
                (from_a, from_b)
            } else {
                (from_b, from_a)
            };
            child_loci.push(pair);
        }
        children.push(Genotype { loci: child_loci });
    }
    Ok(children)
}
