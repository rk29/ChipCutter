@setups @multimodel
Feature: Multi-Model Shared Stock, Part Inclusion, and Unified Verification
  As a CNC Machinist
  I want to arrange multiple independent part models inside a single setup's shared stock, include or exclude parts per setup, persist their placements, and detect cross-part gouges or carryover mismatches
  So that I can nest or machine multi-part jobs reliably on one blank without crashing into neighboring parts

  Scenario: Placing multiple part models in one setup sizes shared stock around all included parts and generates gouge-free toolpaths
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    And relative box stock enclosing all included parts in the setup
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the shared stock bounds enclose all included part models with the configured allowance
    And every setup operation produces a valid toolpath
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Excluding a part from a setup removes it from that setup's shared stock and machining while keeping it machinable in another setup
    Given a multi-model project with two part models across two 3-axis setups
    When I exclude the second part model from Setup 1 and include it in Setup 2
    And I generate toolpaths for all setups
    Then Setup 1 shared stock bounds enclose only the first part model
    And Setup 1 toolpaths machine only the first part model
    And Setup 2 remains able to enclose and machine the second part model independently

  Scenario: Saving and reloading a multi-model project preserves part counts, placements, and inclusion flags
    Given a multi-model project with multiple part models, independent per-part setup placements, and mixed inclusion states
    When I save the project file to disk and reload it
    And I validate the project
    Then the reloaded multi-model project preserves all 2 part models, placement coordinates, and inclusion flags
    And project validation reports zero-errors

  Scenario: Packing and unpacking a multi-model portable bundle preserves all part models, placements, and inclusion states
    Given a multi-model project with multiple part models, independent per-part setup placements, and mixed inclusion states
    When I pack the project into a portable .chipz bundle and unpack it into a new directory
    Then the unpacked portable .chipz bundle preserves all part models, per-part setup placements, and inclusion states identically

  Scenario: Unified multi-body simulation detects a toolpath gouging an adjacent sibling part and identifies the gouged part
    Given a multi-model project with two adjacent part models included in one 3-axis setup
    And a machining operation targeting the first part model whose cut encroaches into the adjacent sibling part
    When I generate toolpaths for the setup
    And I run stock simulation
    Then setup stock simulation reports critical target-part-gouge diagnostic
    And the target-part gouge diagnostic identifies the gouged sibling part model

  Scenario: Stock carryover between two setups warns when relative placements between parts differ across the setups
    Given a multi-model project with two part models and stock carryover from Setup 1 to Setup 2
    When I alter the relative placement between the two part models in Setup 2
    And I validate the project
    Then project validation reports a carryover-placement-mismatch warning
    And the carryover validation warning explains that relative part placements differ between the source and destination setups
