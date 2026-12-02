// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input clk,
    output OSC_CTRL_EN,
    output reg [7:0] q
);
    assign OSC_CTRL_EN = 1'b1;
    reg [7:0] mem [0:511];
    reg [8:0] a = 0;
    always @(posedge clk) begin
        a <= a + 1'b1;
        mem[a] <= a[7:0] ^ 8'h5A;
        q <= mem[a - 9'd1];
    end
endmodule
