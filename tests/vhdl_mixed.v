// Regression test: mixed Verilog top instantiating a VHDL sub-entity.
module top(
    input  clk,
    output clk_en,
    output [3:0] out
);
    assign clk_en = 1'b1;

    wire [7:0] q;
    vhdl_counter u_cnt (
        .clk(clk),
        .q(q)
    );

    assign out = q[7:4] ^ q[3:0];
endmodule
