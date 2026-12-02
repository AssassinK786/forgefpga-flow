// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input clk,
    output OSC_CTRL_EN,
    inout g0,
    inout g1,
    inout g3,
    inout g6,
    output d0,
    output d1,
    output d2,
    output d3,
    output d4,
    output d5,
    output d6,
    output d7,
    output e0,
    output e1,
    output e2
);
    assign OSC_CTRL_EN = 1'b1;
    reg [18:0] cnt = 0;
    always @(posedge clk) cnt <= cnt + 1'b1;
    wire [1:0] phase = cnt[17:16];
    wire oe = ~phase[0];
    wire dat = phase[1];

    assign g0 = oe ? dat : 1'bz;
    assign g1 = oe ? dat : 1'bz;
    assign g3 = oe ? dat : 1'bz;
    assign g6 = oe ? dat : 1'bz;

    reg r_g0, r_g1, r_g3, r_g6;
    always @(posedge clk) begin
        r_g0 <= g0;
        r_g1 <= g1;
        r_g3 <= g3;
        r_g6 <= g6;
    end

    assign d0 = phase[0];
    assign d1 = phase[1];
    assign d2 = r_g0;
    assign d3 = r_g6;
    assign d4 = r_g3 ^ r_g1;
    assign d5 = phase[0];
    assign d6 = phase[0];
    assign d7 = (phase == 2'd0) ? 1'b0 : 1'bz;
    assign e0 = phase[1];
    assign e1 = r_g1;
    assign e2 = r_g6;
endmodule
