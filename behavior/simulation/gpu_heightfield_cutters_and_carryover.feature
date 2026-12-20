@simulation
Feature: Accelerated Top-Down and Shaped-Cutter Stock Simulation, Resolution Tiers, and 90-Degree Indexed Carryover
  As a CNC Machinist
  I want GPU-accelerated top-down 2.5D and shaped-cutter volumetric stock simulations to match standard material removal and metrology, simulation resolution tiers to complete with positive material removal, and 90-degree indexed setups to carry over prior stock
  So that stock verification stays accurate across every cutter profile, resolution level, and multi-setup orientation

  Scenario: GPU-accelerated top-down 2.5D stock simulation matches standard top-down material removal within tolerance
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I run setup stock simulation
    And I run gpu-top-down-25d stock simulation
    Then GPU-accelerated top-down 2.5D stock simulation matches standard remaining-stock volume and removed volume within tolerance

  Scenario Outline: GPU-accelerated volumetric stock simulation matches standard metrology for a <cutter> cutter
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a shaped-cutter operation using the <cutter> profile
    And toolpaths have been generated for the setup
    When I run volumetric-3d stock simulation
    And I run gpu-volumetric-3d stock simulation
    Then GPU-accelerated volumetric stock simulation matches standard remaining-stock metrology within tolerance for the <cutter> cutter
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

    Examples:
      | cutter          |
      | ball-nose       |
      | v-bit           |
      | lollipop        |
      | chamfer-mill    |
      | dovetail-cutter |
      | thread-mill     |

  Scenario Outline: Volumetric stock simulation at <tier> resolution completes with positive material removal and zero critical errors
    Given a pocketed-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I run volumetric-3d stock simulation at <tier> resolution
    Then volumetric stock simulation at <tier> resolution reports positive material removal and zero critical errors

    Examples:
      | tier     |
      | fast     |
      | standard |
      | fine     |

  Scenario: Indexing a part 90 degrees between setups carries over remaining simulated stock
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a indexed-3-plus-1 setup with indexed-90-carryover-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run multi-setup stock simulation
    Then Setup 2 begins from Setup 1's remaining stock rotated by 90 degrees rather than an uncut raw block
    And the simulated stock after Setup 2 preserves the cumulative material removed across the 90-degree index
