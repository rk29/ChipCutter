@simulation
Feature: Accelerated Top-Down and Shaped-Cutter Stock Simulation, Resolution Tiers, and 90-Degree Indexed Carryover
  As a CNC Machinist
  I want GPU-accelerated top-down 2.5D and shaped-cutter volumetric stock simulations to match standard material removal and metrology, simulation resolution tiers to run reliably, and 90-degree indexed setups to carry over prior stock cleanly
  So that stock verification stays accurate across every cutter profile, resolution level, and multi-setup orientation

  @ignore
  Scenario: GPU-accelerated top-down 2.5D stock simulation matches standard top-down material removal within tolerance
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    And I run gpu-top-down-25d stock simulation
    Then GPU-accelerated top-down 2.5D stock simulation matches standard remaining-stock volume and removed volume within tolerance

  @ignore
  Scenario: GPU-accelerated volumetric stock simulation and metrology match standard simulation across shaped cutters
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And shaped-cutter operations covering ball-nose, v-bit, lollipop, chamfer-mill, dovetail-cutter, and thread-mill profiles
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    And I run gpu-volumetric-3d stock simulation
    Then GPU-accelerated volumetric stock simulation matches standard remaining-stock metrology within tolerance for every shaped cutter
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  @ignore
  Scenario: Volumetric stock simulation runs cleanly across fast, standard, and fine simulation resolution tiers
    Given a pocketed-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation at fast resolution
    And I run volumetric-3d stock simulation at standard resolution
    And I run volumetric-3d stock simulation at fine resolution
    Then every simulation resolution tier completes cleanly with consistent material removal within geometric tolerance

  @ignore
  Scenario: Indexing a part 90 degrees between setups carries over remaining simulated stock accurately
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a indexed-3-plus-1 setup with indexed-90-carryover-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run multi-setup stock simulation
    Then Setup 2 begins from Setup 1's remaining stock rotated by 90 degrees rather than an uncut raw block
    And the simulated stock after Setup 2 preserves the cumulative material removed across the 90-degree index
