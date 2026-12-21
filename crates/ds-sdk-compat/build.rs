//! Compila a camada C de compatibilidade do Nintendo DS e gera a tabela fx16.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const SIN_TABLE_SIZE: usize = 4096;
const SIN_QUARTER: usize = SIN_TABLE_SIZE / 4;
const PI_OVER_2_Q30: i64 = 1_686_629_713;

fn q30_mul(left: i64, right: i64) -> i64 {
    (left * right) >> 30
}

fn sin_quarter_fx(index: usize) -> i16 {
    let x = (PI_OVER_2_Q30 * index as i64) / SIN_QUARTER as i64;
    let x2 = q30_mul(x, x);
    let mut term = x;
    let mut accumulator = x;

    term = q30_mul(term, x2) / 6;
    accumulator -= term;
    term = q30_mul(term, x2) / 20;
    accumulator += term;
    term = q30_mul(term, x2) / 42;
    accumulator -= term;
    term = q30_mul(term, x2) / 72;
    accumulator += term;

    ((accumulator + (1 << 17)) >> 18) as i16
}

fn build_sine_table() -> Vec<i16> {
    (0..SIN_TABLE_SIZE)
        .map(|index| {
            let quadrant = index / SIN_QUARTER;
            let offset = index % SIN_QUARTER;
            match quadrant {
                0 => sin_quarter_fx(offset),
                1 => sin_quarter_fx(SIN_QUARTER - offset),
                2 => -sin_quarter_fx(offset),
                _ => -sin_quarter_fx(SIN_QUARTER - offset),
            }
        })
        .collect()
}

fn generate_table_source() -> String {
    let sine = build_sine_table();
    let mut source = String::from(
        "/* Generated fixed-point sine/cosine table. Do not edit. */\n#include \"arkeon_fx_trig.h\"\n\nconst fx16 FX_SinCosTable_[8192] = {\n",
    );

    for index in 0..SIN_TABLE_SIZE {
        let sin = sine[index];
        let cos = sine[(index + SIN_QUARTER) & (SIN_TABLE_SIZE - 1)];
        writeln!(&mut source, "    {sin}, {cos},").expect("writing to String cannot fail");
    }
    source.push_str("};\n");
    source
}

fn main() {
    println!("cargo:rerun-if-changed=src/mi_memory.c");
    println!("cargo:rerun-if-changed=src/mtx.c");
    println!("cargo:rerun-if-changed=src/fx_trig.c");
    println!("cargo:rerun-if-changed=src/fx_arith.c");
    println!("cargo:rerun-if-changed=src/fx_vec.c");
    println!("cargo:rerun-if-changed=include/arkeon_mi.h");
    println!("cargo:rerun-if-changed=include/arkeon_mtx.h");
    println!("cargo:rerun-if-changed=include/arkeon_fx_trig.h");
    println!("cargo:rerun-if-changed=include/arkeon_fx_arith.h");
    println!("cargo:rerun-if-changed=include/arkeon_fx_vec.h");

    let output_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo defines OUT_DIR"));
    let table_source = output_dir.join("fx_sincos_table.c");
    fs::write(&table_source, generate_table_source())
        .expect("write generated fx16 sine/cosine table");

    cc::Build::new()
        .file("src/mi_memory.c")
        .file("src/mtx.c")
        .file("src/fx_trig.c")
        .file("src/fx_arith.c")
        .file("src/fx_vec.c")
        .file(&table_source)
        .include("include")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_ds_sdk_compat");
}
