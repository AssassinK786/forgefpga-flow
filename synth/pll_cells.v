// SPDX-License-Identifier: GPL-3.0-or-later

(* blackbox *)
module SLG_PLL #(
	parameter FBDIV = 40,
	parameter REFDIV = 2,
	parameter POSTDIV1 = 4,
	parameter POSTDIV2 = 2,
	parameter BYPASS = 0,
	parameter REF_CLK_SEL = 0
) (
	input EN,
	output CLKOUT,
	output LOCK
);
endmodule
