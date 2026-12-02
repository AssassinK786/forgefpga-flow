// SPDX-License-Identifier: GPL-3.0-or-later

// Verilog behavioral simulation models of the SLG47910 primitives for sim.sh

`timescale 1ps / 1ps

// The reference clock is the 50 MHz on-chip oscillator.
// CLKOUT runs at 50 MHz * FBDIV / (REFDIV * POSTDIV1 * POSTDIV2), or at 50 MHz with BYPASS=1
// LOCK rises after LOCK_CYCLES cycles of CLKOUT
// The real-world lock-time for the chip is not modelled here.
module SLG_PLL #(
	parameter FBDIV = 40,
	parameter REFDIV = 2,
	parameter POSTDIV1 = 4,
	parameter POSTDIV2 = 2,
	parameter BYPASS = 0,
	parameter REF_CLK_SEL = 0,
	parameter LOCK_CYCLES = 32
) (
	input EN,
	output reg CLKOUT = 1'b0,
	output reg LOCK = 1'b0
);
	localparam real REF_PS = 20000.0;
	localparam real HALF_PS = BYPASS ? REF_PS / 2.0
		: REF_PS * REFDIV * POSTDIV1 * POSTDIV2 / FBDIV / 2.0;

	initial if (REF_CLK_SEL != 0)
		$display("SLG_PLL %m: REF_CLK_SEL=%0d is simulated with the 50 MHz oscillator as reference", REF_CLK_SEL);

	integer cycles = 0;

	// Toggle CLKOUT every half period while EN is 1
	always begin
		wait (EN === 1'b1);
		#(HALF_PS) CLKOUT = (EN === 1'b1) ? ~CLKOUT : 1'b0;
	end

	// EN = 0 stops the clock and drops LOCK
	always @(EN)
		if (EN !== 1'b1) begin
			CLKOUT = 1'b0;
			LOCK = 1'b0;
			cycles = 0;
		end

	always @(posedge CLKOUT)
		if (cycles < LOCK_CYCLES) cycles = cycles + 1;
		else LOCK = 1'b1;
endmodule
