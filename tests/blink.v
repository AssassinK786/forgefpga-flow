// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input clk,
    output OSC_CTRL_EN,
    output led
);
    assign OSC_CTRL_EN = 1'b1;
    reg [23:0] cnt = 0;
    always @(posedge clk) cnt <= cnt + 1'b1;
    assign led = cnt[23];
endmodule
