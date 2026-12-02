// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input clk,
    output OSC_CTRL_EN,
    input [7:0] in_bus,
    output [3:0] out_bus
);
    assign OSC_CTRL_EN = 1'b1;

    reg [3:0] div = 0;
    always @(posedge clk) div <= div + 1'b1;
    wire fab_clk = div[3];

    // Explicit MUXF7 / MUXF8 wide mux
    wire m7a, m7b, m8;
    MUXF7 u7a (.I0(in_bus[0]), .I1(in_bus[1]), .S(div[0]), .O(m7a));
    MUXF7 u7b (.I0(in_bus[2]), .I1(in_bus[3]), .S(div[0]), .O(m7b));
    MUXF8 u8  (.I0(m7a),       .I1(m7b),       .S(div[1]), .O(m8));

    // Transparent latch
    reg lat;
    always @(*) if (div[2]) lat = in_bus[4];

    // Fabric-clocked register (triggers E0 clock loopback)
    reg [1:0] q_fab = 0;
    always @(posedge fab_clk) q_fab <= {m8, lat ^ in_bus[5]};

    assign out_bus = {q_fab, in_bus[6] & in_bus[7], div[2]};
endmodule
