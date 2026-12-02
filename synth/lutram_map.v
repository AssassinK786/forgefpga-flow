// SPDX-License-Identifier: GPL-3.0-or-later

// Map memory_libmap distributed RAM cells to SLG47910 LUTRAM primitives.

module $__SLG47910_RAM32X1S_ (
	input PORT_RW_CLK,
	input PORT_RW_WR_EN,
	input [4:0] PORT_RW_ADDR,
	input [0:0] PORT_RW_WR_DATA,
	output [0:0] PORT_RW_RD_DATA
);
	parameter INIT = 32'h0;
	RAM32X1S #(.INIT(INIT)) _TECHMAP_REPLACE_ (
		.WCLK(PORT_RW_CLK),
		.WE(PORT_RW_WR_EN),
		.A0(PORT_RW_ADDR[0]),
		.A1(PORT_RW_ADDR[1]),
		.A2(PORT_RW_ADDR[2]),
		.A3(PORT_RW_ADDR[3]),
		.A4(PORT_RW_ADDR[4]),
		.D(PORT_RW_WR_DATA[0]),
		.O(PORT_RW_RD_DATA[0])
	);
endmodule

module $__SLG47910_RAM64X1S_ (
	input PORT_RW_CLK,
	input PORT_RW_WR_EN,
	input [5:0] PORT_RW_ADDR,
	input [0:0] PORT_RW_WR_DATA,
	output [0:0] PORT_RW_RD_DATA
);
	parameter INIT = 64'h0;
	RAM64X1S #(.INIT(INIT)) _TECHMAP_REPLACE_ (
		.WCLK(PORT_RW_CLK),
		.WE(PORT_RW_WR_EN),
		.A0(PORT_RW_ADDR[0]),
		.A1(PORT_RW_ADDR[1]),
		.A2(PORT_RW_ADDR[2]),
		.A3(PORT_RW_ADDR[3]),
		.A4(PORT_RW_ADDR[4]),
		.A5(PORT_RW_ADDR[5]),
		.D(PORT_RW_WR_DATA[0]),
		.O(PORT_RW_RD_DATA[0])
	);
endmodule

module $__SLG47910_RAM128X1S_ (
	input PORT_RW_CLK,
	input PORT_RW_WR_EN,
	input [6:0] PORT_RW_ADDR,
	input [0:0] PORT_RW_WR_DATA,
	output [0:0] PORT_RW_RD_DATA
);
	parameter INIT = 128'h0;
	RAM128X1S #(.INIT(INIT)) _TECHMAP_REPLACE_ (
		.WCLK(PORT_RW_CLK),
		.WE(PORT_RW_WR_EN),
		.A0(PORT_RW_ADDR[0]),
		.A1(PORT_RW_ADDR[1]),
		.A2(PORT_RW_ADDR[2]),
		.A3(PORT_RW_ADDR[3]),
		.A4(PORT_RW_ADDR[4]),
		.A5(PORT_RW_ADDR[5]),
		.A6(PORT_RW_ADDR[6]),
		.D(PORT_RW_WR_DATA[0]),
		.O(PORT_RW_RD_DATA[0])
	);
endmodule

module $__SLG47910_RAM32X1D_ (
	input PORT_RW_CLK,
	input PORT_RW_WR_EN,
	input [4:0] PORT_RW_ADDR,
	input [0:0] PORT_RW_WR_DATA,
	output [0:0] PORT_RW_RD_DATA,
	input [4:0] PORT_R_ADDR,
	output [0:0] PORT_R_RD_DATA
);
	parameter INIT = 32'h0;
	RAM32X1D #(.INIT(INIT)) _TECHMAP_REPLACE_ (
		.WCLK(PORT_RW_CLK),
		.WE(PORT_RW_WR_EN),
		.A0(PORT_RW_ADDR[0]),
		.A1(PORT_RW_ADDR[1]),
		.A2(PORT_RW_ADDR[2]),
		.A3(PORT_RW_ADDR[3]),
		.A4(PORT_RW_ADDR[4]),
		.DPRA0(PORT_R_ADDR[0]),
		.DPRA1(PORT_R_ADDR[1]),
		.DPRA2(PORT_R_ADDR[2]),
		.DPRA3(PORT_R_ADDR[3]),
		.DPRA4(PORT_R_ADDR[4]),
		.D(PORT_RW_WR_DATA[0]),
		.SPO(PORT_RW_RD_DATA[0]),
		.DPO(PORT_R_RD_DATA[0])
	);
endmodule

module $__SLG47910_RAM64X1D_ (
	input PORT_RW_CLK,
	input PORT_RW_WR_EN,
	input [5:0] PORT_RW_ADDR,
	input [0:0] PORT_RW_WR_DATA,
	output [0:0] PORT_RW_RD_DATA,
	input [5:0] PORT_R_ADDR,
	output [0:0] PORT_R_RD_DATA
);
	parameter INIT = 64'h0;
	RAM64X1D #(.INIT(INIT)) _TECHMAP_REPLACE_ (
		.WCLK(PORT_RW_CLK),
		.WE(PORT_RW_WR_EN),
		.A0(PORT_RW_ADDR[0]),
		.A1(PORT_RW_ADDR[1]),
		.A2(PORT_RW_ADDR[2]),
		.A3(PORT_RW_ADDR[3]),
		.A4(PORT_RW_ADDR[4]),
		.A5(PORT_RW_ADDR[5]),
		.DPRA0(PORT_R_ADDR[0]),
		.DPRA1(PORT_R_ADDR[1]),
		.DPRA2(PORT_R_ADDR[2]),
		.DPRA3(PORT_R_ADDR[3]),
		.DPRA4(PORT_R_ADDR[4]),
		.DPRA5(PORT_R_ADDR[5]),
		.D(PORT_RW_WR_DATA[0]),
		.SPO(PORT_RW_RD_DATA[0]),
		.DPO(PORT_R_RD_DATA[0])
	);
endmodule
