// SPDX-License-Identifier: GPL-3.0-or-later

(* blackbox *)
module SLG_BRAM #(parameter SLICE = -1) (
	input WCLK, input RCLK,
	input NWEN, input NWCLKEN, input NREN, input NRCLKEN,
	input WCLKINV, input RCLKINV, input PD, input [1:0] RATIO,
	input [8:0] WADDR, input [7:0] WDATA, input [8:0] RADDR, output [7:0] RDATA);
endmodule
