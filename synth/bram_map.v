// SPDX-License-Identifier: GPL-3.0-or-later

module $__SLG47910_BRAM_ (...);
	parameter INIT = 0;
	parameter WIDTH = 8;
	parameter PORT_W_CLK_POL = 1;
	parameter PORT_R_CLK_POL = 1;

	input PORT_W_CLK;
	input PORT_W_WR_EN;
	input [8:0] PORT_W_ADDR;
	input [7:0] PORT_W_WR_DATA;
	input PORT_R_CLK;
	input PORT_R_RD_EN;
	input [8:0] PORT_R_ADDR;
	output [7:0] PORT_R_RD_DATA;

	SLG_BRAM _TECHMAP_REPLACE_ (
		.WCLK(PORT_W_CLK), .RCLK(PORT_R_CLK),
		.NWEN(!PORT_W_WR_EN), .NWCLKEN(1'b0), .NREN(!PORT_R_RD_EN), .NRCLKEN(1'b0),
		.WCLKINV(PORT_W_CLK_POL ? 1'b0 : 1'b1), .RCLKINV(PORT_R_CLK_POL ? 1'b0 : 1'b1),
		.PD(1'b0), .RATIO(2'b00),
		.WADDR(PORT_W_ADDR), .WDATA(PORT_W_WR_DATA), .RADDR(PORT_R_ADDR), .RDATA(PORT_R_RD_DATA));
endmodule
