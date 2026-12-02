// Regression test: posedge + negedge clock domains via CLK_9_INV and IS_WCLK_INVERTED RAM.
module top(
    input clk,
    output osc_en,
    input d_in,
    output [3:0] out
);
    assign osc_en = 1'b1;

    reg [4:0] cnt_pos = 5'd0;
    always @(posedge clk) cnt_pos <= cnt_pos + 1'b1;

    reg [4:0] cnt_neg = 5'd0;
    reg cap_neg = 1'b0;
    always @(negedge clk) begin
        cnt_neg <= cnt_neg + 1'b1;
        cap_neg <= cnt_pos[0] ^ d_in;
    end

    wire ram_o;
    RAM32X1S #(
        .INIT(32'hA5A5_5A5A),
        .IS_WCLK_INVERTED(1'b1)
    ) u_ram (
        .O(ram_o),
        .A0(cnt_neg[0]), .A1(cnt_neg[1]), .A2(cnt_neg[2]), .A3(cnt_neg[3]), .A4(cnt_neg[4]),
        .D(d_in), .WCLK(clk), .WE(cnt_neg[0])
    );

    assign out = {ram_o, cap_neg, cnt_neg[4], cnt_pos[4]};
endmodule
