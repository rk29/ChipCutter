@setups @carryover @simulation
Feature: Multi-Setup Stock Carryover
  As a CNC Machinist
  I want Setup 2 to inherit the remaining stock from Setup 1 after flipping the part
  So that flipped-side simulation reflects prior material removal instead of starting from uncut raw stock

  Scenario: Flipping a part 180 degrees with stock carryover starts Setup 2 from Setup 1's remaining stock
    Given a project with a part model inside raw stock thicker than the part
    And Setup 1 removes material from the top side of the stock
    And Setup 2 flips the part 180 degrees and enables stock carryover from Setup 1
    When I run stock simulation across all setups
    Then Setup 2 begins from the stock already machined by Setup 1 rather than an uncut raw block
    And the simulated stock after Setup 2 preserves the cumulative material removed by both setups
