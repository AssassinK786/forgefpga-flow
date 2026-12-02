// Regression test: dedicated edge IOB input & output flip-flops + IOB="FALSE" opt-out.
module top(
    input clk,
    output osc_en,
    input din,
    output reg out_ff = 1'b0,
    (* IOB = "FALSE" *) output reg out_fab = 1'b0,
    output out_in_obs
);
    assign osc_en = 1'b1;

    reg in_ff = 1'b0;
    reg [7:0] cnt = 8'd0;
    always @(posedge clk) begin
        cnt <= cnt + 1'b1;
        in_ff <= din;
        out_ff <= cnt[7] ^ in_ff;
        out_fab <= cnt[6];
    end

    assign out_in_obs = in_ff;
endmodule
