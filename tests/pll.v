// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input pll_clk,
    input pll_lock,
    output osc_en,
    output pll_en,
    output pll_ref_sel,
    output pll_bypass,
    output [11:0] fbdiv,
    output [5:0] refdiv,
    output [2:0] postdiv1,
    output [2:0] postdiv2,
    output led
);
    assign osc_en      = 1'b1;
    assign pll_en      = 1'b1;
    assign pll_ref_sel = 1'b0;
    assign pll_bypass  = 1'b0;
    assign fbdiv       = 12'd40;
    assign refdiv      = 6'd2;
    assign postdiv1    = 3'd4;
    assign postdiv2    = 3'd2;

    reg [15:0] cnt = 0;
    always @(posedge pll_clk)
        if (pll_lock) cnt <= cnt + 1'b1;

    assign led = cnt[15];
endmodule
