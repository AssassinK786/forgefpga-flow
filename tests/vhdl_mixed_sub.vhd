-- VHDL submodule instantiated by Verilog top (mixed-language regression test).
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity vhdl_counter is
    port (
        clk : in  std_logic;
        q   : out std_logic_vector(7 downto 0)
    );
end entity;

architecture rtl of vhdl_counter is
    signal cnt : unsigned(7 downto 0) := (others => '0');
begin
    process(clk)
    begin
        if rising_edge(clk) then
            cnt <= cnt + 1;
        end if;
    end process;
    q <= std_logic_vector(cnt);
end architecture;
