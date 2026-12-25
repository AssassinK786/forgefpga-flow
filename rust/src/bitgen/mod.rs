// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of the bitgen/*.py core modules (R2). rgraph follows in R3.
#![allow(dead_code)]

pub mod bitstream;
pub mod coords;
pub mod database;
pub mod delay_model;
pub mod rgraph;
pub mod slice_output;
pub mod sm_emit;
pub mod sm_routing;
pub mod sm_writer;
mod sm_tables;

#[cfg(test)]
mod tests;
