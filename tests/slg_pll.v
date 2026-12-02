// Regression test: SLG_PLL blackbox wrapper (no manual PLL_* PCF lines) + simultaneous W0 osc clock.
module top(
    input osc_clk,
    output osc_en,
    output [2:0] out
);
    assign osc_en = 1'b1;

    wire pll_clk, pll_lock;
    SLG_PLL #(
        .FBDIV(40),
        .REFDIV(2),
        .POSTDIV1(4),
        .POSTDIV2(2),
        .BYPASS(0),
        .REF_CLK_SEL(0)
    ) u_pll (
        .EN(1'b1),
        .CLKOUT(pll_clk),
        .LOCK(pll_lock)
    );

    reg [7:0] c_pll = 8'd0;
    always @(posedge pll_clk) c_pll <= c_pll + 1'b1;

    reg [7:0] c_osc = 8'd0;
    always @(posedge osc_clk) c_osc <= c_osc + 1'b1;

    assign out = {c_osc[7], c_pll[7], pll_lock};
endmodule
