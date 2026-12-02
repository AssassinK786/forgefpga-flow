-- Regression test: pure VHDL-2008 design with inferred 512x8 BRAM and falling_edge clock.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity top is
    port (
        clk     : in  std_logic;
        clk_en  : out std_logic;
        we      : in  std_logic;
        q       : out std_logic_vector(7 downto 0);
        neg_bit : out std_logic
    );
end entity;

architecture rtl of top is
    type mem_t is array (0 to 511) of std_logic_vector(7 downto 0);
    signal mem     : mem_t;
    signal addr    : unsigned(8 downto 0) := (others => '0');
    signal neg_reg : std_logic := '0';
begin
    clk_en <= '1';

    process(clk)
    begin
        if rising_edge(clk) then
            addr <= addr + 1;
            if we = '1' then
                mem(to_integer(addr)) <= std_logic_vector(addr(7 downto 0)) xor x"A5";
            end if;
            q <= mem(to_integer(addr));
        end if;
    end process;

    process(clk)
    begin
        if falling_edge(clk) then
            neg_reg <= addr(0);
        end if;
    end process;

    neg_bit <= neg_reg;
end architecture;
