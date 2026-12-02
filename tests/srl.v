// Regression test: SRL16E and SRLC32E shift-register LUTs with non-zero INIT.
module top(
    input clk,
    output osc_en,
    input ce,
    input d_in,
    output [3:0] out
);
    assign osc_en = 1'b1;

    reg [4:0] addr = 5'd0;
    always @(posedge clk) addr <= addr + 1'b1;

    wire q16, q32;
    SRL16E #(.INIT(16'hA53C)) u_srl16 (
        .Q(q16),
        .A0(addr[0]), .A1(addr[1]), .A2(addr[2]), .A3(addr[3]),
        .CE(ce), .CLK(clk), .D(d_in)
    );

    SRLC32E #(.INIT(32'hD693_A53C)) u_srl32 (
        .Q(q32), .Q31(),
        .A(addr),
        .CE(ce), .CLK(clk), .D(d_in)
    );

    reg r16 = 1'b0, r32 = 1'b0;
    always @(posedge clk) begin
        r16 <= q16;
        r32 <= q32;
    end

    assign out = {addr[4], r32, r16, q16 ^ q32};
endmodule
