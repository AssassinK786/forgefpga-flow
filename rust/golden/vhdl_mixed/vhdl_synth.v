module vhdl_counter
  (input  clk,
   output [7:0] q);
  reg [7:0] cnt;
  wire [7:0] n6_o;
  reg [7:0] n9_q;
  assign q = cnt;
  /* <repo>/tests/vhdl_mixed_sub.vhd:14:12  */
  always @*
    cnt = n9_q; // (isignal)
  initial
    cnt = 8'b00000000;
  /* <repo>/tests/vhdl_mixed_sub.vhd:19:24  */
  assign n6_o = cnt + 8'b00000001;
  /* <repo>/tests/vhdl_mixed_sub.vhd:18:9  */
  always @(posedge clk)
    n9_q <= n6_o;
  initial
    n9_q = 8'b00000000;
endmodule
